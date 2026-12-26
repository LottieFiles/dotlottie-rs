use std::ffi::{CStr, CString};
use std::{fs, mem};

use crate::assets::{Assets, UserAssetResolver};
#[cfg(feature = "audio")]
use crate::audio::AudioManager;
use crate::event_queue::EventQueue;
use crate::pixels::Pixels;
#[cfg(feature = "state-machines")]
use crate::state_machine::{Error as StateMachineEngineError, StateMachineEngine};
#[cfg(any(feature = "tvg-wg", all(feature = "webgpu", target_arch = "wasm32")))]
use crate::WgTarget;
use crate::{
    layout::Layout,
    renderer::{Error as LottieRendererError, LottieRenderer},
    tween::{TweenState, TweenStatus},
    Marker,
};
#[cfg(feature = "script")]
use crate::{
    renderer::{multiply_matrices, Overlay},
    script::{Given, InputEvent, Inputs, Log, Script, ScriptError},
};
#[cfg(all(feature = "script", feature = "dotlottie"))]
use crate::{
    script::{InputValue, Kept},
    ManifestInputValue,
};
use crate::{ColorSpace, Renderer, Rgba};
#[cfg(feature = "dotlottie")]
use crate::{DotLottieManager, Manifest};
#[cfg(feature = "audio")]
use std::cell::RefCell;
use std::rc::Rc;
#[cfg(feature = "audio")]
use std::sync::Arc;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("unknown error")]
    Unknown,
    #[error("invalid parameter")]
    InvalidParameter,
    #[error("no animation loaded")]
    AnimationNotLoaded,
    #[error("insufficient condition")]
    InsufficientCondition,
    /// The data is not a readable .lottie archive.
    #[error("not a valid .lottie archive")]
    InvalidArchive,
    /// The .lottie archive has no manifest.
    #[error("no manifest in the .lottie archive")]
    ManifestNotFound,
    /// The .lottie archive has no animation with the requested id, or none at all.
    #[error("animation not found in the .lottie archive")]
    AnimationNotFound,
    /// The animation data is not Lottie JSON the renderer can load.
    #[error("invalid animation data")]
    InvalidAnimation,
}

impl From<LottieRendererError> for Error {
    fn from(err: LottieRendererError) -> Self {
        match err {
            LottieRendererError::InvalidArgument
            | LottieRendererError::InvalidColor
            | LottieRendererError::SlotNotFound
            | LottieRendererError::InvalidSlotValue => Error::InvalidParameter,
            LottieRendererError::AnimationNotLoaded => Error::AnimationNotLoaded,
            LottieRendererError::InvalidAnimation => Error::InvalidAnimation,
            _ => Error::Unknown,
        }
    }
}

#[cfg(feature = "tvg")]
impl From<crate::renderer::TvgError> for Error {
    fn from(err: crate::renderer::TvgError) -> Self {
        use crate::renderer::TvgError;

        match err {
            TvgError::InvalidArgument => Error::InvalidParameter,
            TvgError::InsufficientCondition => Error::InsufficientCondition,
            _ => Error::Unknown,
        }
    }
}

#[cfg(feature = "dotlottie")]
fn archive_error(err: crate::dotlottie::Error) -> Error {
    use crate::dotlottie::Error as ArchiveError;

    match err {
        ArchiveError::FileFindError => Error::ManifestNotFound,
        ArchiveError::AnimationsNotFound => Error::AnimationNotFound,
        _ => Error::InvalidArchive,
    }
}

#[cfg(feature = "dotlottie")]
fn animation_error(err: crate::dotlottie::Error) -> Error {
    match err {
        crate::dotlottie::Error::FileFindError => Error::AnimationNotFound,
        _ => Error::InvalidArchive,
    }
}

/// Set how many worker threads the rendering engine uses. The engine is shared
/// by every player in the process, so this is not a per-player setting: call it
/// before creating the first player. `0`, the default, renders on the calling
/// thread.
///
/// `Err(InsufficientCondition)` if players exist and run on a different count;
/// the engine reads the setting only when its first player is created.
#[cfg(feature = "tvg")]
pub fn set_threads(threads: u32) -> Result<()> {
    Ok(crate::TvgRenderer::set_threads(threads)?)
}

/// The worker thread count set with [`set_threads`].
#[cfg(feature = "tvg")]
pub fn threads() -> u32 {
    crate::TvgRenderer::threads()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub enum Status {
    Idle = 0,
    Playing = 1,
    Paused = 2,
    Stopped = 3,
    Tweening = 4,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub enum Mode {
    Forward,
    Reverse,
    Bounce,
    ReverseBounce,
}

#[cfg(feature = "state-machines")]
impl Mode {
    pub(crate) fn from_json_str(s: &str) -> Option<Mode> {
        Some(match s {
            "Forward" => Mode::Forward,
            "Reverse" => Mode::Reverse,
            "Bounce" => Mode::Bounce,
            "ReverseBounce" => Mode::ReverseBounce,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Forward,
    Reverse,
}

impl Direction {
    fn flip(&self) -> Self {
        match self {
            Direction::Forward => Direction::Reverse,
            Direction::Reverse => Direction::Forward,
        }
    }
}

pub(crate) enum State {
    Idle,
    Stopped,
    Paused,
    Playing,
    Tweening { tween: TweenState, resume: Resume },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resume {
    Stopped,
    Paused,
    Playing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TweenOutcome {
    Completed,
    Cancelled,
}

impl From<Resume> for State {
    fn from(resume: Resume) -> Self {
        match resume {
            Resume::Stopped => State::Stopped,
            Resume::Paused => State::Paused,
            Resume::Playing => State::Playing,
        }
    }
}

/// Events emitted by the player, drained via [`Player::poll_event`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    Load,
    LoadError,
    Play,
    Pause,
    Stop,
    Frame { frame_no: f32 },
    Render { frame_no: f32 },
    Loop { loop_count: u32 },
    Complete,
}

// This is used to pass the loop complete / complete event to the state machine engine
pub enum CompletionEvent {
    None,
    Completed,
    LoopCompleted,
}

/// What a script was loaded from, to start it anew. On the web the package loads the file again.
#[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
enum ScriptFrom {
    /// The .lottie that is loaded, by the id there.
    #[cfg(feature = "dotlottie")]
    File(String),
    Data(Box<[u8]>, [f32; 2]),
}

/// How often the GPU may be gone before a script runs without one: it may be why.
#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
const MAX_GPUS_LOST: u32 = 3;
/// After so many milliseconds with one it is not why.
#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
const GPU_IS_FINE: f32 = 60_000.0;
/// How many go by before another is looked for, where there was none or it is gone so often.
#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
const GPU_REST: f32 = 1000.0;

#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
#[derive(Default)]
struct Losses {
    count: u32,
    /// The milliseconds since the last, or since a GPU was last looked for.
    since: f32,
    /// Whether none was found.
    is_away: bool,
}

pub struct Player {
    /// First, to be dropped while the renderer still is.
    #[cfg(feature = "script")]
    script: Option<Script>,
    #[cfg(all(feature = "script", target_arch = "wasm32"))]
    script_audio: Option<crate::sound::ScriptAudio>,
    #[cfg(feature = "script")]
    script_error: Option<ScriptError>,
    /// What scripts logged that was not polled yet, and the line that was polled last.
    #[cfg(feature = "script")]
    script_log: (Log, CString),
    /// What the next script starts its random numbers from, if the app said.
    #[cfg(feature = "script")]
    script_seed: Option<u32>,
    #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
    script_from: Option<ScriptFrom>,
    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    losses: Losses,
    /// Whether that script, or the one that failed, goes when the file does.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    is_script_of_file: bool,
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    autoplay_scripts: bool,
    /// What inputs were set while no script ran.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    kept_inputs: Kept,
    pub(crate) renderer: Box<dyn LottieRenderer>,
    pixels: Option<Pixels>,
    retired_pixels: Vec<Pixels>,
    state: State,
    tween_outcome: Option<TweenOutcome>,
    elapsed_frames: f32,
    current_loop_count: u32,
    #[cfg(feature = "dotlottie")]
    dotlottie_manager: Option<DotLottieManager>,
    #[cfg(feature = "audio")]
    audio: Option<Rc<RefCell<AudioManager>>>,
    #[cfg(feature = "audio")]
    volume: f32,
    asset_resolver: Option<UserAssetResolver>,
    direction: Direction,
    active_marker: Option<CString>,
    event_queue: EventQueue<PlayerEvent, 16>,
    completion_event: CompletionEvent,
    // Config properties
    mode: Mode,
    loop_animation: bool,
    loop_count: u32,
    speed: f32,
    use_frame_interpolation: bool,
    autoplay: bool,
    layout: Layout,
    #[cfg(feature = "theming")]
    theme_id: Option<CString>,
    #[cfg(feature = "dotlottie")]
    animation_id: Option<CString>,
    #[cfg(feature = "state-machines")]
    state_machine_id: Option<CString>,
}

#[cfg(feature = "tvg")]
impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    #[cfg(feature = "tvg")]
    pub fn new() -> Self {
        Self::with_renderer(crate::TvgRenderer::new())
    }

    #[cfg(feature = "tvg")]
    pub fn load_font(name: &str, data: &[u8]) -> Result<()> {
        use crate::renderer::Renderer;
        Ok(crate::TvgRenderer::load_font(name, data)?)
    }

    #[cfg(feature = "tvg")]
    pub fn unload_font(name: &str) -> Result<()> {
        use crate::renderer::Renderer;
        Ok(crate::TvgRenderer::unload_font(name)?)
    }

    /// Set a resolver for assets outside the dotLottie container (remote URLs,
    /// external paths). Called synchronously on the render thread when ThorVG
    /// first needs the asset; return `None` to skip it. Takes effect on the
    /// next load. The resolver must not call back into the player.
    pub fn set_asset_resolver<F>(&mut self, resolver: F)
    where
        F: Fn(&str) -> Option<Vec<u8>> + 'static,
    {
        self.asset_resolver = Some(Rc::new(resolver));
    }

    pub fn clear_asset_resolver(&mut self) {
        self.asset_resolver = None;
    }

    fn build_asset_resolver(&self) -> Option<crate::renderer::AssetResolver> {
        self.assets().resolver()
    }

    /// Where what an animation, or a script, asks for comes from.
    fn assets(&self) -> Assets {
        Assets {
            #[cfg(feature = "dotlottie")]
            container: self.dotlottie_manager.as_ref().map(|dm| dm.assets()),
            user: self.asset_resolver.clone(),
        }
    }

    pub fn with_renderer<R: Renderer>(renderer: R) -> Self {
        Player {
            #[cfg(feature = "script")]
            script: None,
            #[cfg(all(feature = "script", target_arch = "wasm32"))]
            script_audio: None,
            #[cfg(feature = "script")]
            script_error: None,
            #[cfg(feature = "script")]
            script_log: Default::default(),
            #[cfg(feature = "script")]
            script_seed: None,
            #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
            script_from: None,
            #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
            losses: Losses::default(),
            #[cfg(all(feature = "script", feature = "dotlottie"))]
            is_script_of_file: false,
            #[cfg(all(feature = "script", feature = "dotlottie"))]
            autoplay_scripts: true,
            #[cfg(all(feature = "script", feature = "dotlottie"))]
            kept_inputs: Kept::default(),
            pixels: None,
            retired_pixels: Vec::new(),
            renderer: <dyn LottieRenderer>::new(renderer),
            state: State::Idle,
            tween_outcome: None,
            elapsed_frames: 0.0,
            current_loop_count: 0,
            mode: Mode::Forward,
            loop_animation: false,
            loop_count: 0,
            speed: 1.0,
            use_frame_interpolation: true,
            autoplay: false,
            layout: Layout::default(),
            #[cfg(feature = "theming")]
            theme_id: None,
            #[cfg(feature = "dotlottie")]
            animation_id: None,
            #[cfg(feature = "dotlottie")]
            dotlottie_manager: None,
            #[cfg(feature = "audio")]
            audio: None,
            #[cfg(feature = "audio")]
            volume: 1.0,
            asset_resolver: None,
            direction: Direction::Forward,
            active_marker: None,
            #[cfg(feature = "state-machines")]
            state_machine_id: None,
            event_queue: EventQueue::new(),
            completion_event: CompletionEvent::None,
        }
    }

    pub fn markers(&self) -> &[Marker] {
        self.renderer.markers()
    }

    /// Set the global audio volume multiplier (clamped to [0.0, 1.0]).
    /// Applied on top of per-layer volume; takes effect immediately.
    #[cfg(feature = "audio")]
    pub fn set_audio_volume(&mut self, volume: f32) {
        self.volume = if volume > 0.0 { volume.min(1.0) } else { 0.0 };
        if let Some(am) = &self.audio {
            am.borrow_mut().set_volume(self.volume);
        }
        #[cfg(feature = "script")]
        if let Some(script) = &mut self.script {
            script.sounds(|sounds| sounds.output().set_volume(self.volume));
        }
    }

    #[cfg(feature = "audio")]
    pub fn audio_volume(&self) -> f32 {
        self.volume
    }

    /// Create the audio manager and attach the renderer's audio resolver.
    #[cfg(feature = "audio")]
    fn setup_audio(&mut self) {
        let lookup = self.build_audio_lookup();
        self.audio = Some(Rc::new(RefCell::new(AudioManager::new(lookup))));
        self.attach_audio_resolver();
        if let Some(am) = &self.audio {
            let mut am = am.borrow_mut();
            am.set_rate(self.speed);
            am.set_direction(self.direction == Direction::Forward);
            am.set_volume(self.volume);
        }
        // Anchor at the loaded frame (end_frame for reverse modes), not 0.
        self.audio_set_playhead(self.current_frame());
    }

    /// Sync audio to the playhead after a jump (seek, segment start, tween end).
    #[cfg(feature = "audio")]
    fn audio_sync(&self) {
        if let Some(am) = &self.audio {
            am.borrow_mut().sync();
        }
    }

    #[cfg(feature = "audio")]
    fn audio_set_playhead(&self, frame_no: f32) {
        if let Some(am) = &self.audio {
            let fps = self.frame_rate();
            if fps > 0.0 {
                am.borrow_mut().set_playhead(frame_no / fps);
            }
        }
    }

    #[cfg(feature = "audio")]
    fn audio_set_direction(&self) {
        if let Some(am) = &self.audio {
            am.borrow_mut()
                .set_direction(self.direction == Direction::Forward);
        }
    }

    /// Frames per second; `duration()` is in milliseconds.
    #[cfg(feature = "audio")]
    fn frame_rate(&self) -> f32 {
        let duration_ms = self.duration();
        if duration_ms > 0.0 {
            self.total_frames() * 1000.0 / duration_ms
        } else {
            0.0
        }
    }

    #[cfg(feature = "audio")]
    fn build_audio_lookup(&self) -> crate::audio::AudioSourceLookup {
        #[cfg(feature = "dotlottie")]
        let store = self.dotlottie_manager.as_ref().map(|dm| dm.assets());
        let user = self.asset_resolver.clone();
        Box::new(move |src: &str| {
            if !crate::audio::is_supported_src(src) {
                return None;
            }
            #[cfg(feature = "dotlottie")]
            if let Some(store) = &store {
                if let Some(bytes) = store.get(src) {
                    return Some(Arc::from(bytes));
                }
            }
            user.as_ref()
                .and_then(|resolver| resolver(src))
                .map(Arc::from)
        })
    }

    #[cfg(feature = "audio")]
    fn attach_audio_resolver(&mut self) {
        let Some(am) = self.audio.as_ref().map(Rc::clone) else {
            return;
        };
        let resolver: crate::renderer::AudioResolver = Box::new(move |event| {
            if let Ok(mut manager) = am.try_borrow_mut() {
                manager.on_audio(event);
            }
        });
        let _ = self.renderer.set_audio_resolver(Some(resolver));
    }

    #[cfg(all(test, feature = "audio"))]
    pub(crate) fn audio_active_count(&self) -> usize {
        self.audio
            .as_ref()
            .map_or(0, |am| am.borrow().active_layer_count())
    }

    #[cfg(all(test, feature = "audio"))]
    pub(crate) fn audio_layer_offsets(&self) -> Vec<f32> {
        self.audio
            .as_ref()
            .map_or_else(Vec::new, |am| am.borrow().layer_offsets())
    }

    #[cfg(all(test, feature = "audio"))]
    pub(crate) fn audio_started_count(&self) -> usize {
        self.audio
            .as_ref()
            .map_or(0, |am| am.borrow().started_layer_count())
    }

    #[cfg(all(test, feature = "audio"))]
    pub(crate) fn audio_rate(&self) -> f32 {
        self.audio.as_ref().map_or(1.0, |am| am.borrow().rate())
    }

    #[cfg(all(test, feature = "audio"))]
    pub(crate) fn audio_is_forward(&self) -> bool {
        self.audio
            .as_ref()
            .is_none_or(|am| am.borrow().is_forward())
    }

    pub fn pop_completion_event(&mut self) -> CompletionEvent {
        mem::replace(&mut self.completion_event, CompletionEvent::None)
    }

    #[inline]
    pub(crate) fn start_frame(&self) -> f32 {
        self.renderer.segment().map_or(0.0, |seg| seg.start)
    }

    #[inline]
    pub(crate) fn end_frame(&self) -> f32 {
        self.renderer.segment().map_or(0.0, |seg| seg.end)
    }

    #[inline]
    pub fn status(&self) -> Status {
        match self.state {
            State::Idle => Status::Idle,
            State::Stopped => Status::Stopped,
            State::Paused => Status::Paused,
            State::Playing => Status::Playing,
            State::Tweening { .. } => Status::Tweening,
        }
    }

    fn end_tween(&mut self, outcome: TweenOutcome) {
        if let State::Tweening { resume, .. } = self.state {
            self.state = resume.into();
            self.tween_outcome = Some(outcome);
        }
    }

    pub(crate) fn take_tween_outcome(&mut self) -> Option<TweenOutcome> {
        self.tween_outcome.take()
    }

    pub fn play(&mut self) -> Result<()> {
        match &mut self.state {
            State::Idle => return Err(Error::AnimationNotLoaded),
            State::Playing => return Err(Error::InsufficientCondition),
            State::Tweening { resume, .. } => {
                if *resume == Resume::Playing {
                    return Err(Error::InsufficientCondition);
                }
                *resume = Resume::Playing;

                #[cfg(feature = "audio")]
                if let Some(am) = &self.audio {
                    let mut am = am.borrow_mut();
                    am.sync();
                    am.set_playing(true);
                }

                self.event_queue.push(PlayerEvent::Play);
                return Ok(());
            }
            State::Stopped | State::Paused => {}
        }

        if self.is_complete() && matches!(self.state, State::Stopped) {
            self.elapsed_frames = 0.0;
            match self.mode {
                Mode::Forward | Mode::Bounce => {
                    let _ = self.apply_frame(self.start_frame());
                    self.direction = Direction::Forward;
                }
                Mode::Reverse | Mode::ReverseBounce => {
                    let _ = self.apply_frame(self.end_frame());
                    self.direction = Direction::Reverse;
                }
            }
        } else {
            let frame = self.current_frame();
            self.elapsed_frames = match self.direction {
                Direction::Forward => frame - self.start_frame(),
                Direction::Reverse => self.end_frame() - frame,
            };
        }

        self.state = State::Playing;

        #[cfg(feature = "audio")]
        if let Some(am) = &self.audio {
            let mut am = am.borrow_mut();
            am.set_direction(self.direction == Direction::Forward);
            am.sync();
            am.set_playing(true);
        }

        self.event_queue.push(PlayerEvent::Play);

        Ok(())
    }

    pub fn pause(&mut self) -> Result<()> {
        match &mut self.state {
            State::Idle => return Err(Error::AnimationNotLoaded),
            State::Playing => {}
            State::Tweening { resume, .. } if *resume == Resume::Playing => {
                *resume = Resume::Paused;

                #[cfg(feature = "audio")]
                if let Some(am) = &self.audio {
                    am.borrow_mut().set_playing(false);
                }

                self.event_queue.push(PlayerEvent::Pause);
                return Ok(());
            }
            _ => return Err(Error::InsufficientCondition),
        }
        self.state = State::Paused;

        #[cfg(feature = "audio")]
        if let Some(am) = &self.audio {
            am.borrow_mut().set_playing(false);
        }

        self.event_queue.push(PlayerEvent::Pause);
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        match self.state {
            State::Idle => return Err(Error::AnimationNotLoaded),
            State::Stopped => return Err(Error::InsufficientCondition),
            State::Tweening { .. } => self.end_tween(TweenOutcome::Cancelled),
            State::Playing | State::Paused => {}
        }

        self.state = State::Stopped;

        let start_frame = self.start_frame();
        let end_frame = self.end_frame();

        match self.mode {
            Mode::Forward | Mode::Bounce => {
                let _ = self.apply_frame(start_frame);
            }
            Mode::Reverse | Mode::ReverseBounce => {
                let _ = self.apply_frame(end_frame);
            }
        }

        self.elapsed_frames = 0.0;

        #[cfg(feature = "audio")]
        if let Some(am) = &self.audio {
            am.borrow_mut().stop();
        }

        self.event_queue.push(PlayerEvent::Stop);

        Ok(())
    }

    #[cfg(feature = "dotlottie")]
    pub fn manifest(&self) -> Option<&Manifest> {
        self.dotlottie_manager
            .as_ref()
            .map(|manager| manager.manifest())
    }

    pub fn size(&self) -> (u32, u32) {
        (self.renderer.width(), self.renderer.height())
    }

    #[cfg(feature = "state-machines")]
    pub fn get_state_machine(&self, state_machine_id: &CStr) -> Option<String> {
        let id_str = state_machine_id.to_str().ok()?;

        self.dotlottie_manager
            .as_ref()
            .and_then(|manager| manager.get_state_machine(id_str).ok())
    }

    fn next_frame(&mut self) -> f32 {
        if !matches!(self.state, State::Playing) {
            return self.current_frame();
        }

        let start_frame = self.start_frame();
        let end_frame = self.end_frame();

        // elapsed_frames is already in frame-space (scaled by fps in advance_frames)
        let mut next_frame = match self.direction {
            Direction::Forward => start_frame + self.elapsed_frames,
            Direction::Reverse => end_frame - self.elapsed_frames,
        };

        // Apply frame interpolation
        next_frame = if self.use_frame_interpolation {
            (next_frame * 1000.0).round() * 0.001
        } else {
            next_frame.round()
        };

        // Clamp the next frame to the start & end frames
        next_frame = next_frame.clamp(start_frame, end_frame);

        // Handle different modes
        next_frame = match self.mode {
            Mode::Forward => self.handle_forward_mode(next_frame, end_frame),
            Mode::Reverse => self.handle_reverse_mode(next_frame, start_frame),
            Mode::Bounce => self.handle_bounce_mode(next_frame, start_frame, end_frame),
            Mode::ReverseBounce => {
                self.handle_reverse_bounce_mode(next_frame, start_frame, end_frame)
            }
        };

        next_frame
    }

    #[inline]
    fn should_increment_loop(&self) -> bool {
        if !self.loop_animation {
            return false;
        }

        // Unlimited looping: always increment
        if self.loop_count == 0 {
            return true;
        }

        // Counted looping: increment until reaching the configured count
        self.current_loop_count < self.loop_count
    }

    #[inline]
    fn handle_forward_mode(&mut self, next_frame: f32, end_frame: f32) -> f32 {
        if next_frame >= end_frame {
            if self.should_increment_loop() {
                self.current_loop_count += 1;
                self.elapsed_frames = 0.0;
            }

            end_frame
        } else {
            next_frame
        }
    }

    #[inline]
    fn handle_reverse_mode(&mut self, next_frame: f32, start_frame: f32) -> f32 {
        if next_frame <= start_frame {
            if self.should_increment_loop() {
                self.current_loop_count += 1;
                self.elapsed_frames = 0.0;
            }

            start_frame
        } else {
            next_frame
        }
    }

    #[inline]
    fn handle_bounce_mode(&mut self, next_frame: f32, start_frame: f32, end_frame: f32) -> f32 {
        match self.direction {
            Direction::Forward => {
                if next_frame >= end_frame {
                    self.direction = Direction::Reverse;
                    self.elapsed_frames = 0.0;
                    #[cfg(feature = "audio")]
                    self.audio_set_direction();

                    end_frame
                } else {
                    next_frame
                }
            }
            Direction::Reverse => {
                if next_frame <= start_frame {
                    if self.should_increment_loop() {
                        self.current_loop_count += 1;
                        self.direction = Direction::Forward;
                        self.elapsed_frames = 0.0;
                        #[cfg(feature = "audio")]
                        self.audio_set_direction();
                    }

                    start_frame
                } else {
                    next_frame
                }
            }
        }
    }

    #[inline]
    fn handle_reverse_bounce_mode(
        &mut self,
        next_frame: f32,
        start_frame: f32,
        end_frame: f32,
    ) -> f32 {
        match self.direction {
            Direction::Reverse => {
                if next_frame <= start_frame {
                    self.direction = Direction::Forward;
                    self.elapsed_frames = 0.0;
                    #[cfg(feature = "audio")]
                    self.audio_set_direction();
                    start_frame
                } else {
                    next_frame
                }
            }
            Direction::Forward => {
                if next_frame >= end_frame {
                    if self.should_increment_loop() {
                        self.current_loop_count += 1;
                        self.direction = Direction::Reverse;
                        self.elapsed_frames = 0.0;
                        #[cfg(feature = "audio")]
                        self.audio_set_direction();
                    }

                    end_frame
                } else {
                    next_frame
                }
            }
        }
    }

    #[inline]
    fn advance_frames(&mut self, dt: f32) {
        if matches!(self.state, State::Playing) {
            let duration = self.duration();
            if duration > 0.0 {
                let fps = self.total_frames() / duration;
                self.elapsed_frames += dt * self.speed * fps;
            }
        }
    }

    /// Set the frame number to be rendered next.
    ///
    /// # Arguments
    ///
    /// * `no` - The frame number to set.
    ///
    /// # Returns
    ///
    /// Returns `Ok(())` if the frame number is valid and updated and an error variant otherwise.
    ///
    /// The frame number is considered valid if it's within the range of the start and end frames.
    ///
    /// Internal: set the renderer frame and push events.
    /// Does NOT update `elapsed_frames`.
    fn apply_frame(&mut self, no: f32) -> Result<()> {
        if no < self.start_frame() || no > self.end_frame() {
            return Err(Error::InvalidParameter);
        }

        // Must precede set_frame: resolver events anchor against the playhead.
        #[cfg(feature = "audio")]
        self.audio_set_playhead(no);
        self.renderer.set_frame(no)?;
        self.event_queue.push(PlayerEvent::Frame { frame_no: no });

        Ok(())
    }

    /// Set the frame number and sync playback position.
    ///
    /// Playback will continue from this frame on the next `tick()`.
    pub fn set_frame(&mut self, no: f32) -> Result<()> {
        self.apply_frame(no)?;
        self.elapsed_frames = match self.direction {
            Direction::Forward => no - self.start_frame(),
            Direction::Reverse => self.end_frame() - no,
        };
        #[cfg(feature = "audio")]
        self.audio_sync();
        Ok(())
    }

    pub fn set_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<()> {
        self.renderer.set_viewport(x, y, w, h)?;
        Ok(())
    }

    fn emit_on_complete(&mut self) {
        self.completion_event = CompletionEvent::Completed;
        self.event_queue.push(PlayerEvent::Complete);
    }

    pub fn emit_on_loop(&mut self) {
        self.completion_event = CompletionEvent::LoopCompleted;
        self.event_queue.push(PlayerEvent::Loop {
            loop_count: self.current_loop_count(),
        });
    }

    /// Whether all that changed was drawn.
    fn is_drawn(&self) -> bool {
        !self.renderer.updated()
    }

    pub fn render(&mut self) -> Result<()> {
        #[cfg(feature = "script")]
        self.fit_script();
        self.renderer.render()?;

        // It is not where a window is hidden.
        if self.is_drawn() {
            let frame_no = self.current_frame();
            self.event_queue.push(PlayerEvent::Render { frame_no });
        }

        // Completion logic only applies during active playback — not when the
        // caller renders manually (e.g. scrubbing while paused/stopped).
        if matches!(self.state, State::Playing) && self.is_complete() {
            if self.loop_animation {
                let count_complete =
                    self.loop_count > 0 && self.current_loop_count() >= self.loop_count;

                if count_complete {
                    // Put the animation in a stop state, otherwise we can keep looping if we call tick()
                    // Do it before emiting complete, otherwise it will pause the animation at the wrong stages in state machines
                    let _ = self.stop();
                }

                // The resolver won't re-announce layers that stay in range
                // across the wrap, so resync to the new cycle's start.
                #[cfg(feature = "audio")]
                if !count_complete {
                    let wrap_frame = match self.mode {
                        Mode::Forward | Mode::Bounce => self.start_frame(),
                        Mode::Reverse | Mode::ReverseBounce => self.end_frame(),
                    };
                    self.audio_set_playhead(wrap_frame);
                    self.audio_sync();
                }

                self.emit_on_loop();

                if count_complete {
                    self.emit_on_complete();
                    self.reset_current_loop_count();
                }
            } else {
                self.state = State::Stopped;
                self.emit_on_complete();
            }
        }

        Ok(())
    }

    pub fn total_frames(&self) -> f32 {
        self.renderer.total_frames().unwrap_or(0.0)
    }

    pub fn duration(&self) -> f32 {
        self.renderer.duration().unwrap_or(0.0)
    }

    pub fn current_frame(&self) -> f32 {
        self.renderer.current_frame()
    }

    pub fn current_loop_count(&self) -> u32 {
        self.current_loop_count
    }

    pub fn reset_current_loop_count(&mut self) {
        self.current_loop_count = 0;
    }

    /// The animation's own `(width, height)`, as authored.
    pub fn animation_size(&self) -> (f32, f32) {
        (
            self.renderer.picture_width(),
            self.renderer.picture_height(),
        )
    }

    pub fn set_marker(&mut self, marker_name: Option<&CStr>) {
        if let Some(name) = marker_name {
            if self.active_marker.as_deref() == Some(name) {
                return;
            }

            let seg = self
                .renderer
                .markers()
                .iter()
                .find(|m| m.name.as_c_str() == name)
                .map(|m| m.segment);

            if let Some(seg) = seg {
                let _ = self.renderer.set_segment(Some(seg));
                self.active_marker = Some(name.to_owned());

                let frame = self.current_frame();
                if frame < seg.start || frame > seg.end {
                    self.elapsed_frames = 0.0;
                    let _ = self.apply_frame(seg.start);
                    #[cfg(feature = "audio")]
                    self.audio_sync();
                }
            }
        } else {
            let _ = self.renderer.set_segment(None);
            self.active_marker = None;
        }
    }

    pub fn active_marker(&self) -> Option<&CStr> {
        self.active_marker.as_deref()
    }

    pub fn set_layout(&mut self, layout: Layout) -> Result<()> {
        self.renderer.set_layout(&layout)?;

        self.layout = layout;

        Ok(())
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.flip_direction_if_needed(mode);
            self.mode = mode;
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    fn flip_direction_if_needed(&mut self, new_mode: Mode) {
        let should_flip = matches!(
            (new_mode, self.direction),
            (Mode::Forward | Mode::Bounce, Direction::Reverse)
                | (Mode::Reverse | Mode::ReverseBounce, Direction::Forward)
        );

        if should_flip {
            let frame = self.current_frame();
            self.direction = self.direction.flip();
            self.elapsed_frames = match self.direction {
                Direction::Forward => frame - self.start_frame(),
                Direction::Reverse => self.end_frame() - frame,
            };
            #[cfg(feature = "audio")]
            self.audio_set_direction();
        }
    }

    pub fn set_background(&mut self, color: Rgba) -> Result<()> {
        Ok(self.renderer.set_background(color)?)
    }

    pub fn background(&self) -> Rgba {
        self.renderer.background()
    }

    pub fn set_speed(&mut self, speed: f32) {
        if self.speed != speed && speed > 0.0 {
            self.speed = speed;
            #[cfg(feature = "audio")]
            if let Some(am) = &self.audio {
                am.borrow_mut().set_rate(speed);
            }
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn set_loop(&mut self, loop_animation: bool) {
        if self.loop_animation != loop_animation {
            self.current_loop_count = 0;
            self.loop_animation = loop_animation;
        }
    }

    pub fn loop_animation(&self) -> bool {
        self.loop_animation
    }

    pub fn set_loop_count(&mut self, loop_count: u32) {
        if self.loop_count != loop_count {
            self.current_loop_count = 0;
            self.loop_count = loop_count;
        }
    }

    pub fn loop_count(&self) -> u32 {
        self.loop_count
    }

    pub fn set_autoplay(&mut self, autoplay: bool) {
        self.autoplay = autoplay;
        if autoplay {
            let _ = self.play();
        } else {
            let _ = self.pause();
        }
    }

    pub fn autoplay(&self) -> bool {
        self.autoplay
    }

    pub fn set_use_frame_interpolation(&mut self, enabled: bool) {
        self.use_frame_interpolation = enabled;
    }

    pub fn use_frame_interpolation(&self) -> bool {
        self.use_frame_interpolation
    }

    pub fn set_segment(&mut self, segment: Option<crate::Segment>) -> Result<()> {
        self.renderer
            .set_segment(segment)
            .map_err(|_| Error::InvalidParameter)?;
        self.active_marker = None;
        Ok(())
    }

    pub fn segment(&self) -> Result<crate::Segment> {
        Ok(self.renderer.segment()?)
    }

    /// Draws into a pixel buffer this player owns. Read it with [`pixels`].
    ///
    /// The buffer holds `width * height` pixels, row by row, and lives as long
    /// as the player. Calling this again with the same pixel count keeps the
    /// buffer; any other size replaces it.
    ///
    /// # Returns
    /// `Err(InvalidParameter)` if either dimension is zero or the buffer
    /// cannot be allocated, `Err` on setup failure. The previous target stays
    /// in use on error.
    ///
    /// [`pixels`]: Player::pixels
    pub fn set_sw_target(
        &mut self,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidParameter);
        }
        let len =
            crate::renderer::sw_target_len(width, width, height).ok_or(Error::InvalidParameter)?;

        let fresh = match &self.pixels {
            Some(current) if current.len() == len => None,
            _ => Some(Pixels::new(len).ok_or(Error::InvalidParameter)?),
        };
        let Some(pixels) = fresh.as_ref().or(self.pixels.as_ref()) else {
            return Err(Error::InvalidParameter);
        };

        let target = unsafe {
            self.renderer
                .set_sw_target(pixels.as_ptr(), width, width, height, color_space)
        };

        match target {
            Ok(()) => {
                if fresh.is_some() {
                    self.pixels = fresh;
                }
                self.retired_pixels.clear();
                Ok(())
            }
            Err(err) => {
                self.retired_pixels.extend(fresh);
                Err(err.into())
            }
        }
    }

    /// The pixels of the target set with [`set_sw_target`], as they were after
    /// the last render. Empty if the player owns no software target.
    ///
    /// [`set_sw_target`]: Player::set_sw_target
    pub fn pixels(&self) -> &[u32] {
        self.pixels.as_ref().map_or(&[], Pixels::as_slice)
    }

    /// Draws into memory the caller owns, such as a platform bitmap or a
    /// region of a buffer several players share.
    ///
    /// `stride` is the number of pixels between the start of consecutive rows.
    /// Pass `width` when the buffer holds only this target. A larger stride
    /// targets a region of a wider buffer that starts at the first pixel of
    /// `buffer`. The buffer must hold at least `stride * (height - 1) + width`
    /// pixels.
    ///
    /// # Safety
    ///
    /// `buffer` must be valid for reads and writes of its whole length until
    /// this player is given another target or dropped, and nothing else may
    /// access those pixels while the player ticks or renders. That holds even
    /// if this returns `Err`.
    ///
    /// # Returns
    /// `Err(InvalidParameter)` if `buffer` is null or too small, or `width`
    /// exceeds `stride`, `Err` on setup failure.
    pub unsafe fn set_sw_target_raw(
        &mut self,
        buffer: *mut [u32],
        stride: u32,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<()> {
        if buffer.is_null()
            || crate::renderer::sw_target_len(stride, width, height)
                .is_none_or(|len| buffer.len() < len)
        {
            return Err(Error::InvalidParameter);
        }

        self.renderer
            .set_sw_target(buffer, stride, width, height, color_space)?;

        self.pixels = None;
        self.retired_pixels.clear();

        Ok(())
    }

    /// Set OpenGL rendering target.
    ///
    /// `display` and `surface` may hold null pointers on platforms that do not require them
    /// (e.g., macOS CGL only needs `context`). On EGL-based platforms (Android, Linux) all
    /// three handles are typically required.
    ///
    /// All handles must remain valid while the player is using them and the GL context must be
    /// current on the calling thread when rendering.
    pub fn set_gl_target<
        D: crate::renderer::GlDisplay,
        S: crate::renderer::GlSurface,
        C: crate::renderer::GlContext,
    >(
        &mut self,
        display: &D,
        surface: &S,
        context: &C,
        id: i32,
        width: u32,
        height: u32,
    ) -> Result<()> {
        self.renderer
            .set_gl_target(display, surface, context, id, width, height)?;
        Ok(())
    }

    /// Draws on a window with WebGPU from now on, at this size in pixels. Set it again when the
    /// size changes.
    ///
    /// None lets go of the window before it ends, as when a phone puts the app away. All that is
    /// loaded stays, and is drawn on the next one.
    ///
    /// The player finds the GPU itself, and all players share it. When that is lost, the next
    /// [`Self::tick`] goes on with another, and a script starts anew with the inputs it had.
    ///
    /// Fails if no GPU can draw on it at that size, and if the player already draws in another way
    /// than with WebGPU.
    ///
    /// # Safety
    /// What the window points to stays alive until another is set, or none, or until the player is
    /// dropped.
    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    pub unsafe fn set_wg_target(
        &mut self,
        window: Option<crate::Window>,
        width: u32,
        height: u32,
    ) -> Result<()> {
        let target = WgTarget::Window(window);
        // SAFETY: the caller's.
        unsafe { self.renderer.set_wg_target(target, width, height)? };

        Ok(())
    }

    /// Draws on the `WGPUSurface` of a page. If its device is lost, [`Self::unload`] what is loaded,
    /// set one of a new device, and load it again: what is loaded has something on the first, and
    /// with another this fails until then.
    ///
    /// # Safety
    /// Both stay alive until others are set, or until the player is dropped.
    #[cfg(all(feature = "webgpu", target_arch = "wasm32"))]
    pub(crate) unsafe fn set_wg_surface(
        &mut self,
        device: *mut std::ffi::c_void,
        surface: *mut std::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<()> {
        let target = WgTarget::Surface { device, surface };
        // SAFETY: the caller's.
        unsafe { self.renderer.set_wg_target(target, width, height)? };

        Ok(())
    }

    /// Draws on a `WGPUTexture`, for tests and benches.
    ///
    /// # Safety
    /// Both stay alive until others are set, or until the player is dropped.
    #[cfg(all(
        feature = "script-gpu",
        any(test, feature = "script-bench"),
        not(target_arch = "wasm32")
    ))]
    pub(crate) unsafe fn set_wg_texture(
        &mut self,
        device: *mut std::ffi::c_void,
        texture: *mut std::ffi::c_void,
        [width, height]: [u32; 2],
    ) -> Result<()> {
        let target = WgTarget::Texture { device, texture };
        // SAFETY: the caller's.
        unsafe { self.renderer.set_wg_target(target, width, height)? };

        Ok(())
    }

    /// Has all be there again if the GPU is gone that it was drawn with. False if there is none
    /// so far, and nothing can be drawn.
    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    fn recover(&mut self, dt: f32) -> bool {
        self.losses.since += dt;
        let Losses {
            count,
            since,
            is_away,
        } = self.losses;
        if !self.renderer.is_lost() {
            if since > GPU_IS_FINE {
                self.losses.count = 0;
            }
            return true;
        }
        if since < GPU_REST && (is_away || count >= MAX_GPUS_LOST) {
            return false;
        }
        self.losses.since = 0.0;

        #[cfg(feature = "script-gpu")]
        let had_script = self.script.is_some();
        #[cfg(feature = "script")]
        let script = &mut self.script;
        #[cfg(all(feature = "script", feature = "dotlottie"))]
        let kept = &mut self.kept_inputs;
        let mut is_gone = false;
        let renewed = self.renderer.renew(&mut || {
            is_gone = true;
            #[cfg(feature = "script")]
            {
                #[cfg(feature = "dotlottie")]
                if let Some(script) = &script {
                    keep_inputs(script, kept);
                }
                *script = None;
            }
        });
        self.losses.is_away = !is_gone;
        if !is_gone {
            return false;
        }
        self.losses.count += 1;
        if renewed.is_ok() {
            #[cfg(feature = "audio")]
            self.attach_audio_resolver();
            if let State::Tweening { tween, .. } = &self.state {
                let _ = self.renderer.set_frame(tween.from);
                let _ = self.renderer.tween_to(tween.to);
            }
        }
        #[cfg(feature = "script-gpu")]
        if had_script {
            self.restart_script();
        }

        true
    }

    fn load_animation_common<F>(&mut self, loader: F) -> Result<()>
    where
        F: FnOnce(&mut dyn LottieRenderer) -> std::result::Result<(), LottieRendererError>,
    {
        self.end_tween(TweenOutcome::Cancelled);
        self.state = State::Idle;
        self.elapsed_frames = 0.0;
        self.current_loop_count = 0;

        let loaded = loader(&mut *self.renderer);
        let laid_out = self.renderer.set_layout(&self.layout);
        loaded.and(laid_out).map_err(|err| match Error::from(err) {
            Error::Unknown if self.renderer.width() == 0 || self.renderer.height() == 0 => {
                Error::InsufficientCondition
            }
            err => err,
        })?;

        self.state = State::Stopped;

        let start_frame = self.start_frame();
        let end_frame = self.end_frame();

        match self.mode {
            Mode::Forward | Mode::Bounce => {
                let _ = self.apply_frame(start_frame);
                self.direction = Direction::Forward;
            }
            Mode::Reverse | Mode::ReverseBounce => {
                let _ = self.apply_frame(end_frame);
                self.direction = Direction::Reverse;
            }
        }

        let _ = self.renderer.render();

        Ok(())
    }

    pub fn load_animation_data(&mut self, animation_data: &str) -> Result<()> {
        #[cfg(feature = "dotlottie")]
        {
            self.dotlottie_manager = None;
            self.animation_id = None;
            #[cfg(feature = "script")]
            self.unload_file_script();
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }

        let resolver = self.build_asset_resolver();
        let result = self
            .load_animation_common(move |renderer| renderer.load_data(animation_data, resolver));

        if result.is_ok() {
            #[cfg(feature = "audio")]
            self.setup_audio();

            self.event_queue.push(PlayerEvent::Load);
            if self.autoplay {
                let _ = self.play();
            }
        } else {
            self.event_queue.push(PlayerEvent::LoadError);
        }

        result
    }

    pub fn load_animation_path(&mut self, file_path: &CStr) -> Result<()> {
        #[cfg(feature = "dotlottie")]
        {
            self.dotlottie_manager = None;
            self.animation_id = None;
            #[cfg(feature = "script")]
            self.unload_file_script();
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }
        let result = (|| {
            let path_str = file_path.to_str().map_err(|_| Error::InvalidParameter)?;
            let data = fs::read_to_string(path_str).map_err(|_| Error::InvalidParameter)?;

            self.load_animation_data(&data)
        })();

        result.inspect_err(|_| {
            self.event_queue.push(PlayerEvent::LoadError);
        })
    }

    /// Lets go of all that is loaded and of the script, as before the first file. What was set
    /// stays, and the next script starts with the inputs of this one.
    ///
    /// It is for a page whose GPU is lost, see [`Self::set_wg_surface`].
    #[cfg(any(all(test, feature = "script-gpu"), target_arch = "wasm32"))]
    pub(crate) fn unload(&mut self) -> Result<()> {
        #[cfg(feature = "script")]
        {
            #[cfg(feature = "dotlottie")]
            if let Some(script) = &self.script {
                keep_inputs(script, &mut self.kept_inputs);
            }
            self.unload_script();
        }
        self.end_tween(TweenOutcome::Cancelled);
        self.state = State::Idle;
        self.elapsed_frames = 0.0;
        self.current_loop_count = 0;
        #[cfg(feature = "dotlottie")]
        {
            self.dotlottie_manager = None;
            self.animation_id = None;
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }

        Ok(self.renderer.let_go()?)
    }

    /// Loads a .lottie, and what its manifest says starts with it: an animation, a script
    /// over it, or a script alone. A script that fails does not keep the file from being
    /// loaded, see [`Self::script_error`], and [`Self::set_autoplay_scripts`] has none
    /// start.
    #[cfg(feature = "dotlottie")]
    pub fn load_dotlottie_data(&mut self, file_data: &[u8]) -> Result<()> {
        #[cfg(feature = "dotlottie")]
        {
            self.animation_id = None;
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }
        let manager = DotLottieManager::new(file_data).map_err(archive_error)?;
        let animation_id = manager.active_animation_id().map(CString::new);
        let animation = animation_id
            .is_some()
            .then(|| manager.get_active_animation().map_err(animation_error))
            .transpose()?;

        #[cfg(feature = "script")]
        self.unload_file_script();
        self.dotlottie_manager = Some(manager);

        let result = match animation {
            Some(animation) => {
                let resolver = self.build_asset_resolver();
                self.load_animation_common(move |renderer| renderer.load_data(&animation, resolver))
            }
            #[cfg(feature = "script")]
            None => {
                let emptied = self.load_animation_common(|renderer| renderer.unload());
                self.state = State::Idle;
                emptied
            }
            #[cfg(not(feature = "script"))]
            None => return Err(Error::AnimationNotFound),
        };

        if result.is_ok() {
            self.animation_id = animation_id.and_then(std::result::Result::ok);

            #[cfg(feature = "audio")]
            self.setup_audio();

            self.event_queue.push(PlayerEvent::Load);

            if self.autoplay {
                let _ = self.play();
            }
        } else {
            self.event_queue.push(PlayerEvent::LoadError);
        }

        if result == Err(Error::InvalidAnimation) {
            return result;
        }
        #[cfg(feature = "script")]
        self.start_initial_script();

        Ok(())
    }

    #[cfg(feature = "dotlottie")]
    pub fn load_animation(&mut self, animation_id: &CStr) -> Result<()> {
        let anim_id_str = animation_id.to_str().map_err(|_| Error::InvalidParameter)?;

        if let Some(manager) = &mut self.dotlottie_manager {
            #[cfg(feature = "theming")]
            let saved_theme_id = self.theme_id.clone();

            let lookup_id = if anim_id_str.is_empty() {
                manager.active_animation_id().unwrap_or_default()
            } else {
                anim_id_str
            };
            let animation_data = manager.get_animation(lookup_id);

            let result = match animation_data {
                Ok(animation_data) => {
                    let resolver = self.build_asset_resolver();
                    self.load_animation_common(move |renderer| {
                        renderer.load_data(&animation_data, resolver)
                    })
                }
                Err(error) => Err(animation_error(error)),
            };

            if result.is_ok() {
                self.animation_id = Some(animation_id.to_owned());

                #[cfg(feature = "audio")]
                self.setup_audio();

                #[cfg(feature = "theming")]
                if let Some(ref theme_id_cstr) = saved_theme_id {
                    self.theme_id = None;
                    let _ = self.set_theme(theme_id_cstr);
                }

                self.event_queue.push(PlayerEvent::Load);
                if self.autoplay {
                    let _ = self.play();
                }
            } else {
                self.event_queue.push(PlayerEvent::LoadError);
            }

            result
        } else {
            Err(Error::InsufficientCondition)
        }
    }

    pub fn is_complete(&self) -> bool {
        if matches!(self.state, State::Idle | State::Tweening { .. }) {
            return false;
        }

        match self.mode {
            Mode::Forward => self.current_frame() >= self.end_frame(),
            Mode::Reverse => self.current_frame() <= self.start_frame(),
            Mode::Bounce => {
                // Enables firing loop_complete if loop_count is enabled.
                // Avoid firing at initial start frame before any loop has completed.
                if self.loop_animation && self.loop_count > 0 {
                    self.current_loop_count() > 0 && self.current_frame() <= self.start_frame()
                } else {
                    // Enables firing complete if loop_animation = false
                    self.current_frame() <= self.start_frame()
                        && self.direction == Direction::Reverse
                }
            }
            Mode::ReverseBounce => {
                // Enables firing loop_complete if loop_count is enabled.
                // Avoid firing at initial end frame before any loop has completed.
                if self.loop_animation && self.loop_count > 0 {
                    self.current_loop_count() > 0 && self.current_frame() >= self.end_frame()
                } else {
                    // Enables firing complete if loop_animation = false
                    self.current_frame() >= self.end_frame() && self.direction == Direction::Forward
                }
            }
        }
    }

    #[cfg(feature = "theming")]
    pub fn set_theme(&mut self, theme_id: &CStr) -> Result<()> {
        if self.theme_id.as_deref() == Some(theme_id) {
            return Ok(());
        }

        if theme_id.is_empty() {
            self.theme_id = None;
            self.renderer.reset_slots();
            return Ok(());
        }

        if self.dotlottie_manager.is_none() {
            return Err(Error::InsufficientCondition);
        }

        let theme_exists = self
            .manifest()
            .and_then(|manifest| manifest.themes.as_ref())
            .is_some_and(|themes| {
                themes
                    .iter()
                    .any(|theme| theme.id.as_bytes() == theme_id.to_bytes())
            });

        if !theme_exists {
            return Err(Error::InvalidParameter);
        }

        let can_set_theme = self.manifest().is_some_and(|manifest| {
            manifest.animations.iter().any(|animation| {
                match &animation.themes {
                    None => true, // Animation supports all themes
                    Some(themes) => themes.iter().any(|id| id.as_bytes() == theme_id.to_bytes()),
                }
            })
        });

        if !can_set_theme {
            return Err(Error::InsufficientCondition);
        }

        let Ok(theme_id_str) = theme_id.to_str() else {
            return Err(Error::InvalidParameter);
        };

        let result = self
            .dotlottie_manager
            .as_mut()
            .and_then(|manager| manager.get_theme(theme_id_str).ok())
            .map(|theme| {
                let anim_id_str = self
                    .animation_id
                    .as_deref()
                    .and_then(|c| c.to_str().ok())
                    .unwrap_or("");

                let slots = theme.to_slot_types(anim_id_str);
                self.apply_slot_types(slots)
            })
            .unwrap_or(Err(Error::InvalidArchive));

        if result.is_ok() {
            self.theme_id = Some(theme_id.to_owned());
        }

        result
    }

    #[cfg(feature = "theming")]
    pub fn reset_theme(&mut self) -> Result<()> {
        self.theme_id = None;
        self.renderer.reset_slots();
        Ok(())
    }

    #[cfg(feature = "theming")]
    pub fn set_theme_data(&mut self, theme_data: &CStr) -> Result<()> {
        let theme_data_str = theme_data.to_str().map_err(|_| Error::InvalidParameter)?;

        let theme = theme_data_str
            .parse::<crate::theme::Theme>()
            .map_err(|_| Error::InvalidParameter)?;

        let anim_id_str = self
            .animation_id
            .as_deref()
            .and_then(|c| c.to_str().ok())
            .unwrap_or("");

        let slots = theme.to_slot_types(anim_id_str);

        self.apply_slot_types(slots)
    }

    fn apply_slot_types(
        &mut self,
        slots: std::collections::BTreeMap<String, crate::renderer::SlotType>,
    ) -> Result<()> {
        use crate::renderer::SlotType;

        for (slot_id, slot_type) in slots {
            match slot_type {
                SlotType::Color(slot) => self.renderer.set_color_slot(&slot_id, slot)?,
                SlotType::Gradient(slot) => self.renderer.set_gradient_slot(&slot_id, slot)?,
                SlotType::Image(slot) => {
                    let slot = self.normalize_image_slot(&slot_id, slot);
                    self.renderer.set_image_slot(&slot_id, slot)?
                }
                SlotType::Text(slot) => self.renderer.set_text_slot(&slot_id, slot)?,
                SlotType::Scalar(slot) => self.renderer.set_scalar_slot(&slot_id, slot)?,
                SlotType::Vector(slot) => self.renderer.set_vector_slot(&slot_id, slot)?,
                SlotType::Position(slot) => self.renderer.set_position_slot(&slot_id, slot)?,
                SlotType::BezierPath(slot) => self.renderer.set_bezier_path_slot(&slot_id, slot)?,
            };
        }

        Ok(())
    }

    pub fn set_color_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::ColorSlot,
    ) -> Result<()> {
        self.renderer.set_color_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_gradient_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::GradientSlot,
    ) -> Result<()> {
        self.renderer.set_gradient_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_image_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::ImageSlot,
    ) -> Result<()> {
        let slot = self.normalize_image_slot(slot_id, slot);
        self.renderer.set_image_slot(slot_id, slot)?;
        Ok(())
    }

    /// Carry over the `w`/`h` of the asset being replaced when the override
    /// omits them, so a replacement fills the box the animation lays out for it.
    /// Paths pass through verbatim; the asset resolver serves them.
    fn normalize_image_slot(
        &self,
        slot_id: &str,
        mut slot: crate::renderer::ImageSlot,
    ) -> crate::renderer::ImageSlot {
        if !slot.has_dimensions() {
            if let Some(crate::renderer::SlotType::Image(default)) =
                self.renderer.default_slot(slot_id)
            {
                if let (Some(width), Some(height)) = (default.width, default.height) {
                    slot = slot.with_dimensions(width, height);
                }
            }
        }

        slot
    }

    fn normalize_image_slots(
        &self,
        slots: &mut std::collections::BTreeMap<String, crate::renderer::SlotType>,
    ) {
        for (slot_id, slot_type) in slots.iter_mut() {
            if let crate::renderer::SlotType::Image(slot) = slot_type {
                *slot = self.normalize_image_slot(slot_id, slot.clone());
            }
        }
    }

    pub fn set_text_slot(&mut self, slot_id: &str, slot: crate::renderer::TextSlot) -> Result<()> {
        self.renderer.set_text_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_scalar_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::ScalarSlot,
    ) -> Result<()> {
        self.renderer.set_scalar_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_vector_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::VectorSlot,
    ) -> Result<()> {
        self.renderer.set_vector_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_position_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::PositionSlot,
    ) -> Result<()> {
        self.renderer.set_position_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn set_bezier_path_slot(
        &mut self,
        slot_id: &str,
        slot: crate::renderer::BezierPathSlot,
    ) -> Result<()> {
        self.renderer.set_bezier_path_slot(slot_id, slot)?;
        Ok(())
    }

    pub fn clear_slots(&mut self) -> Result<()> {
        self.renderer.clear_slots()?;
        Ok(())
    }

    pub fn clear_slot(&mut self, slot_id: &str) -> Result<()> {
        self.renderer.clear_slot(slot_id)?;
        Ok(())
    }

    pub fn set_slots(
        &mut self,
        mut slots: std::collections::BTreeMap<String, crate::renderer::SlotType>,
    ) -> Result<()> {
        self.normalize_image_slots(&mut slots);
        self.renderer.set_slots(slots)?;
        Ok(())
    }

    pub fn set_slots_str(&mut self, slots_json: &str) -> Result<()> {
        use crate::renderer::slots::slots_from_json_string;

        if slots_json.is_empty() {
            return self.clear_slots();
        }

        match slots_from_json_string(slots_json) {
            Ok(slots) => self.apply_slot_types(slots),
            Err(_) => Err(Error::InvalidParameter),
        }
    }

    pub fn get_slot_ids(&self) -> Vec<String> {
        self.renderer.get_slot_ids()
    }

    pub fn get_slot_type(&self, slot_id: &str) -> String {
        self.renderer.get_slot_type(slot_id)
    }

    pub fn get_slot_str(&self, slot_id: &str) -> String {
        self.renderer.get_slot_str(slot_id)
    }

    pub fn get_slots_str(&self) -> String {
        self.renderer.get_slots_str()
    }

    pub fn set_slot_str(&mut self, slot_id: &str, json: &str) -> Result<()> {
        if self.renderer.get_slot_type(slot_id) == "image" {
            let parsed = crate::renderer::slots::parse_slot_from_json("image", json)
                .ok_or(Error::InvalidParameter)?;

            if let crate::renderer::SlotType::Image(slot) = parsed {
                let slot = self.normalize_image_slot(slot_id, slot);
                self.renderer.set_image_slot(slot_id, slot)?;

                return Ok(());
            }
        }

        self.renderer.set_slot_str(slot_id, json)?;
        Ok(())
    }

    pub fn reset_slot(&mut self, slot_id: &str) -> Result<()> {
        self.renderer.reset_slot(slot_id)?;
        Ok(())
    }

    pub fn reset_slots(&mut self) -> bool {
        self.renderer.reset_slots()
    }

    pub fn set_quality(&mut self, quality: u8) -> Result<()> {
        self.renderer.set_quality(quality)?;
        Ok(())
    }

    #[cfg(feature = "dotlottie")]
    pub fn animation_id(&self) -> Option<&CStr> {
        Some(self.animation_id.as_ref()?)
    }

    #[cfg(feature = "theming")]
    pub fn theme_id(&self) -> Option<&CStr> {
        self.theme_id.as_deref()
    }

    #[cfg(feature = "state-machines")]
    pub fn state_machine_id(&self) -> Option<&CStr> {
        self.state_machine_id.as_deref()
    }

    /// Starts a tween, retargeting one already in flight from its current pose.
    pub fn tween(&mut self, to: f32, duration: f32, easing: [f32; 4]) -> Result<()> {
        let resume = match self.state {
            State::Idle => return Err(Error::AnimationNotLoaded),
            State::Tweening { resume, .. } => resume,
            State::Stopped => Resume::Stopped,
            State::Paused => Resume::Paused,
            State::Playing => Resume::Playing,
        };

        let tween = TweenState::new(self.current_frame(), to, duration, easing)?;
        self.renderer.tween_to(to)?;
        // Retargeting keeps the replaced tween's progress, which would skip this update.
        self.renderer.tween_go(0.0)?;

        self.tween_outcome = None;
        self.state = State::Tweening { tween, resume };
        Ok(())
    }

    /// Cancels an in-flight tween, returning to the frame it started from. The blended
    /// pose ThorVG is showing does not correspond to any frame, so it cannot be held.
    pub(crate) fn cancel_tween(&mut self) {
        let from = match self.state {
            State::Tweening { ref tween, .. } => tween.from,
            _ => return,
        };
        self.end_tween(TweenOutcome::Cancelled);
        self.renderer.sync_current_frame(from);
        let _ = self.apply_frame(from);
        #[cfg(feature = "audio")]
        self.audio_sync();
    }

    #[inline]
    pub fn is_tweening(&self) -> bool {
        matches!(self.state, State::Tweening { .. })
    }

    pub(crate) fn sync_tween_frame(&mut self, frame: f32) {
        self.renderer.sync_current_frame(frame);
        self.elapsed_frames = match self.direction {
            Direction::Forward => frame - self.start_frame(),
            Direction::Reverse => self.end_frame() - frame,
        };
    }

    pub fn tween_advance(&mut self, dt: f32) -> Result<TweenStatus> {
        let (status, progress, to) = match &mut self.state {
            State::Tweening { tween, .. } => {
                let (status, progress) = tween.update(dt);
                (status, progress, tween.to)
            }
            _ => return Err(Error::InsufficientCondition),
        };

        if let Err(e) = self.renderer.tween_go(progress) {
            self.end_tween(TweenOutcome::Cancelled);
            return Err(e.into());
        }

        if status == TweenStatus::Completed {
            // A finished tween sits exactly on its target frame.
            self.renderer.sync_current_frame(to);
            self.elapsed_frames = match self.direction {
                Direction::Forward => to - self.start_frame(),
                Direction::Reverse => self.end_frame() - to,
            };
            #[cfg(feature = "audio")]
            {
                self.audio_set_playhead(to);
                self.audio_sync();
            }
            self.end_tween(TweenOutcome::Completed);
        }

        Ok(status)
    }

    pub fn get_transform(&self) -> Vec<f32> {
        self.renderer
            .get_transform()
            .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
            .to_vec()
    }

    pub fn set_transform(&mut self, transform: Vec<f32>) -> Result<()> {
        if transform.len() != 9 {
            return Err(Error::InvalidParameter);
        }
        let transform_array: [f32; 9] = [
            transform[0],
            transform[1],
            transform[2],
            transform[3],
            transform[4],
            transform[5],
            transform[6],
            transform[7],
            transform[8],
        ];
        self.renderer.set_transform(&transform_array)?;
        Ok(())
    }

    /// Starts a script of the .lottie that is loaded, by its id. Its stage is as large as
    /// the manifest says, or else as the animation that is loaded. It runs until other
    /// content is loaded, but goes on when [`Self::load_animation`] loads another
    /// animation of the file.
    ///
    /// Otherwise it is as [`Self::load_script_data`].
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn load_script(&mut self, id: &CStr) -> std::result::Result<(), ScriptError> {
        self.load_file_script(&id.to_string_lossy())
    }

    #[cfg(all(feature = "script", feature = "dotlottie"))]
    fn load_file_script(&mut self, id: &str) -> std::result::Result<(), ScriptError> {
        self.unload_script();
        let started = self.start_file_script(id);
        self.script_error = started.as_ref().err().cloned();
        self.is_script_of_file = true;
        #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
        {
            self.script_from = Some(ScriptFrom::File(id.to_owned()));
        }

        started
    }

    #[cfg(all(feature = "script", feature = "dotlottie"))]
    fn start_file_script(&mut self, id: &str) -> std::result::Result<(), ScriptError> {
        let not_found = || ScriptError::NotFound(id.to_owned());
        let manager = self.dotlottie_manager.as_ref().ok_or_else(not_found)?;
        let mut listed = manager.manifest().scripts.iter().flatten();
        let listed = listed.find(|script| script.id == id);
        let size = listed.and_then(|script| script.size);
        let mut inputs = Box::<Inputs>::default();
        for input in listed.into_iter().flat_map(|script| &script.inputs) {
            let value = match &input.value {
                ManifestInputValue::Number(number) => InputValue::Number(*number),
                ManifestInputValue::Boolean(is) => InputValue::Boolean(*is),
                ManifestInputValue::Color(color) => InputValue::Color(*color),
                ManifestInputValue::Choice(choice) => InputValue::Choice(*choice),
                ManifestInputValue::Text(text) => InputValue::Text(text),
                ManifestInputValue::Trigger => InputValue::Trigger(0),
                ManifestInputValue::Numbers(numbers) => InputValue::Numbers(numbers),
            };
            if let Ok(id) = CString::new(&*input.id) {
                inputs.add(&id, value, input.readonly);
            }
        }
        let (width, height) = size.map_or_else(|| self.animation_size(), Into::into);
        let store = manager.assets();
        let wasm = store.script(id).ok_or_else(not_found)?;

        self.start_script(&wasm, width, height, inputs)
    }

    /// The script that the manifest says starts with the file. If it fails the file is
    /// still loaded, and [`Self::script_error`] has the reason.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    fn start_initial_script(&mut self) {
        let initial = self
            .manifest()
            .and_then(|manifest| manifest.initial.as_ref());
        let id = initial.and_then(|initial| initial.script.clone());
        if let Some(id) = id.filter(|_| self.autoplay_scripts) {
            let _ = self.load_file_script(&id);
        }
    }

    /// Stops the script if it is of the file that was loaded.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    fn unload_file_script(&mut self) {
        if self.is_script_of_file {
            self.unload_script();
        }
    }

    /// Whether a .lottie that is loaded from now on starts the script that its manifest
    /// says starts with it, which it does unless told not to. [`Self::load_script`] and
    /// [`Self::load_script_data`] start one either way.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn set_autoplay_scripts(&mut self, autoplay: bool) {
        self.autoplay_scripts = autoplay;
    }

    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn autoplay_scripts(&self) -> bool {
        self.autoplay_scripts
    }

    /// Loads a script, a WebAssembly module built against `wit/script.wit`, and
    /// runs its `init`. What it composes is drawn over the animation, if one is
    /// loaded, on a stage of `width` by `height` that is laid out as an
    /// animation of that size is. It takes the place of the script before it, and
    /// runs until it is unloaded.
    ///
    /// A render target must be set. Why one was not loaded is also what
    /// [`Self::script_error`] then answers. It has no inputs, as those are what the
    /// manifest of a .lottie lists.
    #[cfg(feature = "script")]
    pub fn load_script_data(
        &mut self,
        wasm: &[u8],
        width: f32,
        height: f32,
    ) -> std::result::Result<(), ScriptError> {
        self.unload_script();
        let started = self.start_script(wasm, width, height, Box::default());
        self.script_error = started.as_ref().err().cloned();
        #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
        {
            self.script_from = Some(ScriptFrom::Data(wasm.into(), [width, height]));
        }

        started
    }

    #[cfg(feature = "script")]
    fn start_script(
        &mut self,
        wasm: &[u8],
        width: f32,
        height: f32,
        #[cfg_attr(not(feature = "dotlottie"), allow(unused_mut))] mut inputs: Box<Inputs>,
    ) -> std::result::Result<(), ScriptError> {
        if self.renderer.width() == 0 || self.renderer.height() == 0 {
            return Err(ScriptError::NoTarget);
        }
        if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
            return Err(ScriptError::Unsupported("a stage of no size"));
        }
        #[cfg(feature = "dotlottie")]
        self.kept_inputs.give(&mut inputs);
        let size = [width, height];
        let (matrix, canvas) = self.stage(size);
        let given = Given {
            assets: self.assets(),
            output: self.sound_output(),
            inputs,
            log: self.script_log.0.clone(),
            seed: self.script_seed.unwrap_or_else(crate::script::random),
            #[cfg(feature = "script-gpu")]
            gpu: self.script_gpu(),
        };
        let mut script = Script::load_on(wasm, size, given, &matrix, canvas)?;
        let overlay = script.scene(|scene| Overlay(scene.paint().cast()));
        // SAFETY: the scene is `self.script`'s from here on, and is taken off
        // the renderer before that is dropped.
        unsafe { self.renderer.set_overlay(Some(overlay)) }.map_err(|_| ScriptError::NoTarget)?;
        self.script = Some(script);
        // Not before: one that does not start leaves them to the next.
        #[cfg(feature = "dotlottie")]
        {
            self.kept_inputs = Kept::default();
        }

        Ok(())
    }

    /// What plays the sounds of the next script.
    #[cfg(feature = "script")]
    fn sound_output(&self) -> crate::sound::Output {
        #[cfg(feature = "audio")]
        let volume = self.volume;
        #[cfg(not(feature = "audio"))]
        let volume = 1.0;
        #[cfg(target_arch = "wasm32")]
        return crate::sound::Output::on(self.script_audio.clone(), volume);
        #[cfg(not(target_arch = "wasm32"))]
        crate::sound::Output::new(volume)
    }

    /// Has the scripts that are loaded from now on play their sounds by `page`. Without it
    /// they are not heard.
    #[cfg(all(feature = "script", target_arch = "wasm32"))]
    pub fn set_script_audio(&mut self, page: Option<crate::sound::ScriptAudio>) {
        self.script_audio = page;
    }

    /// Stops the script, if there is one, and clears what it drew.
    #[cfg(feature = "script")]
    pub fn unload_script(&mut self) {
        self.script_error = None;
        #[cfg(feature = "dotlottie")]
        {
            self.is_script_of_file = false;
        }
        #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
        {
            self.script_from = None;
        }
        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        {
            self.losses.count = 0;
        }
        self.drop_script();
    }

    /// The `WGPUDevice` that a script draws with, or null if there is none for it.
    #[cfg(feature = "script-gpu")]
    fn script_gpu(&self) -> *mut std::ffi::c_void {
        #[cfg(not(target_arch = "wasm32"))]
        if self.losses.count >= MAX_GPUS_LOST {
            return std::ptr::null_mut();
        }

        self.renderer.wg_device()
    }

    /// Has the GPU be gone that all is drawn with.
    #[cfg(all(test, feature = "tvg-wg", not(target_arch = "wasm32")))]
    pub(crate) fn lose_gpu(&mut self) {
        // SAFETY: it is alive.
        unsafe { crate::webgpu::native::bench::lose(self.renderer.wg_device().cast()) };
    }

    /// Starts the script anew that ended with the GPU: all that it drew is gone too, and it does
    /// not know.
    #[cfg(all(feature = "script-gpu", not(target_arch = "wasm32")))]
    fn restart_script(&mut self) {
        let from = self.script_from.take();
        let started = match &from {
            #[cfg(feature = "dotlottie")]
            Some(ScriptFrom::File(id)) => self.start_file_script(id),
            Some(ScriptFrom::Data(wasm, [width, height])) => {
                self.start_script(wasm, *width, *height, Box::default())
            }
            None => Ok(()),
        };
        self.script_error = started.err();
        self.script_from = from;
    }

    /// Whether there is a script, which draws in each [`Self::tick`] also when no animation
    /// plays. It is until it is unloaded, or is stopped as it fails.
    #[cfg(feature = "script")]
    pub fn is_script_running(&self) -> bool {
        self.script.is_some()
    }

    /// Why the last script was not loaded, or was stopped: it failed or did not
    /// return. The animation plays on.
    #[cfg(feature = "script")]
    pub fn script_error(&self) -> Option<&ScriptError> {
        self.script_error.as_ref()
    }

    /// The next line that a script logged, for who builds it. Call this after each
    /// [`Self::tick`], and after a script is loaded, until it answers none.
    ///
    /// The last 256 lines are kept, also when the script failed or was unloaded.
    #[cfg(feature = "script")]
    pub fn poll_script_log(&mut self) -> Option<&CStr> {
        let (log, line) = &mut self.script_log;
        *line = log.take()?;

        Some(line)
    }

    /// Has the scripts that are loaded from now on start their random numbers from `seed`, so
    /// as to have the same run again. Without this it is another number for each.
    #[cfg(feature = "script")]
    pub fn set_script_seed(&mut self, seed: u32) {
        self.script_seed = Some(seed);
    }

    #[cfg(feature = "script")]
    fn drop_script(&mut self) {
        if self.script.is_some() {
            // SAFETY: it names no paint. Should it fail, the canvas still holds
            // a reference of its own.
            let _ = unsafe { self.renderer.set_overlay(None) };
            self.script = None;
        }
    }

    /// Hands the script something that happened, for its next `update`. Its place is in
    /// pixels of the canvas, and the script has it on its stage. There may be any number
    /// of them before a [`Self::tick`], and without a script that asks for input they are
    /// ignored.
    ///
    /// Fails if it is of no kind there is, or if one of its numbers is not finite.
    #[cfg(feature = "script")]
    pub fn script_device_event(&mut self, event: &InputEvent) -> Result<()> {
        if !event.is_valid() {
            return Err(Error::InvalidParameter);
        }
        if let Some(script) = &mut self.script {
            script.push(event);
        }

        Ok(())
    }

    /// Sets one of the script's inputs, which the manifest lists with it
    /// ([`crate::ManifestScript::inputs`]), or fires it. The script has it in its next
    /// `update`.
    ///
    /// Without a script it is kept for the next that starts, which has it in its `init`:
    /// set what a script is to start with before the file is loaded, or before
    /// [`Self::load_script`]. An input that the next one does not have is then ignored.
    ///
    /// Fails if a number is not finite. While a script runs it also fails if that has no
    /// such input, or one of another kind, if it is `readonly`, or if the texts and lists
    /// of all its inputs come to more than 16 MiB.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn set_script_input(&mut self, id: &CStr, value: InputValue<'_>) -> Result<()> {
        if self.script.is_some() {
            let index = self.script_input_index(id);
            return self.set_script_input_at(index.ok_or(Error::InvalidParameter)?, value);
        }
        if !value.is_valid() {
            return Err(Error::InvalidParameter);
        }
        self.kept_inputs.set(id, value);

        Ok(())
    }

    /// Where an input of the script that runs is in its list: to set or read many each
    /// frame without having them looked up by their ids.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn script_input_index(&self, id: &CStr) -> Option<u32> {
        self.script.as_ref()?.inputs()?.number(id)
    }

    /// The same as [`Self::set_script_input`], by the index of the input. It needs a script
    /// that runs.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn set_script_input_at(&mut self, index: u32, value: InputValue<'_>) -> Result<()> {
        let inputs = self.script.as_mut().and_then(Script::inputs_mut);
        let inputs = inputs.ok_or(Error::InvalidParameter)?;
        if !value.is_valid() || inputs.is_readonly(index) {
            return Err(Error::InvalidParameter);
        }

        inputs
            .set(index, value)
            .map_err(|_| Error::InvalidParameter)
    }

    /// What an input of the script that runs is now, whoever set it. Of a trigger, how
    /// often the script fired it since that was last polled.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn script_input(&self, id: &CStr) -> Option<InputValue<'_>> {
        self.script_input_at(self.script_input_index(id)?)
    }

    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn script_input_at(&self, index: u32) -> Option<InputValue<'_>> {
        self.script.as_ref()?.inputs()?.value(index)
    }

    /// The next input that the script has set or fired, and what it is now. Call this after
    /// each [`Self::tick`] until it answers none.
    ///
    /// One that was set many times is answered once, and one that was set to what it was
    /// is not. Triggers come last, so that all that was set along with them is known.
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    pub fn poll_script_input(&mut self) -> Option<(&CStr, InputValue<'_>)> {
        let inputs = self.script.as_mut()?.inputs_mut()?;
        let (index, times) = inputs.poll()?;
        let value = match inputs.value(index)? {
            InputValue::Trigger(_) => InputValue::Trigger(times),
            value => value,
        };

        Some((inputs.id(index)?, value))
    }

    /// How a stage of that size is on the canvas, and how large the canvas is.
    #[cfg(feature = "script")]
    fn stage(&self, [width, height]: [f32; 2]) -> ([f32; 9], [f32; 2]) {
        let canvas = [self.renderer.width(), self.renderer.height()].map(|side| side as f32);
        let layout = self
            .layout
            .to_transform_matrix(canvas[0], canvas[1], width, height);
        let matrix = match self.renderer.get_transform() {
            Ok(user) => multiply_matrices(&user, &layout),
            Err(_) => layout,
        };

        (matrix, canvas)
    }

    /// Has the script's scene where the canvas and the layout have it by now.
    #[cfg(feature = "script")]
    fn fit_script(&mut self) {
        let Some(size) = self.script.as_ref().map(Script::size) else {
            return;
        };
        let (matrix, _) = self.stage(size);
        if self
            .script
            .as_mut()
            .is_some_and(|script| script.fit(&matrix))
        {
            self.renderer.invalidate();
        }
    }

    #[cfg(feature = "script")]
    fn run_script(&mut self, dt: f32) {
        let Some(size) = self.script.as_ref().map(Script::size) else {
            return;
        };
        let (matrix, canvas) = self.stage(size);
        let Some(script) = &mut self.script else {
            return;
        };
        let ran = script
            .tell(&matrix, canvas)
            .and_then(|()| script.update(dt / 1000.0))
            .map(|is_changed| script.fit(&matrix) || is_changed);
        match ran {
            Ok(true) => self.renderer.invalidate(),
            Ok(false) => {}
            Err(error) => {
                self.script_error = Some(error);
                self.drop_script();
            }
        }
    }

    /// Poll for the next event from the event queue
    ///
    /// Returns Some(event) if an event is available, None if the queue is empty.
    pub fn poll_event(&mut self) -> Option<PlayerEvent> {
        self.event_queue.poll()
    }

    /// Advance the animation by `dt` milliseconds and render if the frame changed.
    ///
    /// Returns `Ok(true)` when a new frame was rendered, `Ok(false)` when the
    /// frame was unchanged and rendering was skipped.
    pub fn tick(&mut self, dt: f32) -> Result<bool> {
        let dt = dt.max(0.0);

        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        if !self.recover(dt) {
            return Ok(false);
        }
        #[cfg(feature = "script")]
        self.run_script(dt);

        if matches!(self.state, State::Tweening { .. }) {
            match self.tween_advance(dt) {
                Ok(_) => {
                    self.render()?;
                    Ok(self.is_drawn())
                }
                Err(e) => Err(e),
            }
        } else {
            self.advance_frames(dt);
            let next_frame = self.next_frame();

            if next_frame == self.current_frame() && !self.renderer.updated() {
                return Ok(false);
            }

            if next_frame != self.current_frame() {
                let _ = self.apply_frame(next_frame);
            }
            self.render()?;
            Ok(self.is_drawn())
        }
    }

    #[cfg(feature = "state-machines")]
    pub fn state_machine_load<'a>(
        &'a mut self,
        state_machine_id: &CStr,
    ) -> std::result::Result<StateMachineEngine<'a>, StateMachineEngineError> {
        let machine = match self.get_state_machine(state_machine_id) {
            Some(m) => m, // String is owned, no borrow issue
            None => return Err(StateMachineEngineError::CreationError),
        };

        self.state_machine_id = Some(state_machine_id.to_owned());

        StateMachineEngine::new(&machine, self, None)
    }

    #[cfg(feature = "state-machines")]
    pub fn state_machine_load_data<'a>(
        &'a mut self,
        state_machine: &str,
    ) -> std::result::Result<StateMachineEngine<'a>, StateMachineEngineError> {
        StateMachineEngine::new(state_machine, self, None)
    }
}

/// Has the next script start with the inputs of this one.
#[cfg(all(
    feature = "script",
    feature = "dotlottie",
    any(feature = "tvg-wg", target_arch = "wasm32")
))]
fn keep_inputs(script: &Script, kept: &mut Kept) {
    let Some(inputs) = script.inputs() else {
        return;
    };
    let ids = (0..).map_while(|number| Some((inputs.id(number)?, inputs.value(number)?)));
    // What was fired was told.
    for (id, value) in ids.filter(|(_, value)| !matches!(value, InputValue::Trigger(_))) {
        kept.set(id, value);
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn resume_maps_to_matching_state() {
        assert!(matches!(State::from(Resume::Stopped), State::Stopped));
        assert!(matches!(State::from(Resume::Paused), State::Paused));
        assert!(matches!(State::from(Resume::Playing), State::Playing));
    }
}

#[cfg(test)]
#[cfg(all(feature = "tvg", feature = "dotlottie"))]
mod load_error_tests {
    use super::Error;
    use crate::dotlottie::build_zip;
    use crate::{ColorSpace, Player};

    const MANIFEST: &[u8] = br#"{"version":"2","animations":[{"id":"a"}]}"#;
    const ANIMATION: &[u8] = include_bytes!("../assets/animations/lottie/test.json");

    fn load(load: impl FnOnce(&mut Player) -> super::Result<()>) -> super::Result<()> {
        let mut player = Player::new();
        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        load(&mut player)
    }

    fn load_archive(entries: &[(&str, &[u8], bool)]) -> super::Result<()> {
        let archive = build_zip(entries);
        load(|player| player.load_dotlottie_data(&archive))
    }

    #[test]
    fn bytes_that_are_not_an_archive() {
        assert_eq!(
            load(|player| player.load_dotlottie_data(b"not a zip")),
            Err(Error::InvalidArchive)
        );
    }

    #[test]
    fn archive_without_a_manifest() {
        assert_eq!(
            load_archive(&[("a/a.json", ANIMATION, false)]),
            Err(Error::ManifestNotFound)
        );
    }

    #[test]
    fn archive_with_an_unreadable_manifest() {
        assert_eq!(
            load_archive(&[("manifest.json", b"not json", false)]),
            Err(Error::InvalidArchive)
        );
    }

    #[test]
    fn manifest_that_lists_no_animations() {
        assert_eq!(
            load_archive(&[("manifest.json", br#"{"animations":[]}"#, false)]),
            Err(Error::AnimationNotFound)
        );
    }

    #[test]
    fn manifest_naming_an_animation_the_archive_lacks() {
        assert_eq!(
            load_archive(&[("manifest.json", MANIFEST, false)]),
            Err(Error::AnimationNotFound)
        );
    }

    #[test]
    fn animation_that_is_not_lottie() {
        assert_eq!(
            load_archive(&[
                ("manifest.json", MANIFEST, false),
                ("a/a.json", b"not lottie", false)
            ]),
            Err(Error::InvalidAnimation)
        );
        assert_eq!(
            load(|player| player.load_animation_data("not lottie")),
            Err(Error::InvalidAnimation)
        );
    }

    #[test]
    fn animation_id_the_archive_lacks() {
        let archive = build_zip(&[
            ("manifest.json", MANIFEST, false),
            ("a/a.json", ANIMATION, true),
        ]);
        let result = load(|player| {
            player.load_dotlottie_data(&archive)?;
            assert!(player.total_frames() > 0.0);
            player.load_animation(c"missing")
        });
        assert_eq!(result, Err(Error::AnimationNotFound));
    }

    #[test]
    fn animation_id_with_no_archive_loaded() {
        assert_eq!(
            load(|player| player.load_animation(c"a")),
            Err(Error::InsufficientCondition)
        );
    }

    #[test]
    fn animation_loaded_before_a_render_target() {
        let json = std::str::from_utf8(ANIMATION).unwrap();
        let mut player = Player::new();

        assert_eq!(
            player.load_animation_data(json),
            Err(Error::InsufficientCondition)
        );
        assert_eq!(
            player.load_animation_data("not lottie"),
            Err(Error::InvalidAnimation)
        );

        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        assert_eq!(player.load_animation_data(json), Ok(()));
    }

    #[test]
    fn archive_opens_without_a_render_target() {
        let archive = build_zip(&[
            ("manifest.json", MANIFEST, false),
            ("a/a.json", ANIMATION, false),
        ]);
        let mut player = Player::new();
        assert_eq!(player.load_dotlottie_data(&archive), Ok(()));
        assert!(player.manifest().is_some());
    }
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod asset_resolver_tests {
    use crate::{ColorSpace, Player};

    static RED_PNG: &[u8] = include_bytes!("../assets/images/red.png");

    const EXTERNAL_ASSETS_JSON: &str =
        include_str!("../assets/animations/lottie/external_assets.json");

    fn render_first_frame(player: &mut Player) {
        let _ = player.set_frame(0.0);
        let _ = player.render();
    }

    #[test]
    fn user_asset_resolver_supplies_remote_image() {
        let mut player = Player::new();
        player
            .set_sw_target(128, 128, ColorSpace::ABGR8888)
            .unwrap();
        player
            .set_asset_resolver(|src: &str| src.starts_with("https://").then(|| RED_PNG.to_vec()));
        player.load_animation_data(EXTERNAL_ASSETS_JSON).unwrap();
        render_first_frame(&mut player);
        assert!(
            player.pixels().iter().any(|&px| px != 0),
            "resolver-supplied remote image should render"
        );
    }

    #[cfg(feature = "dotlottie")]
    #[test]
    fn container_image_renders_via_resolver() {
        let mut player = Player::new();
        player
            .set_sw_target(256, 256, ColorSpace::ABGR8888)
            .unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/image.lottie");
        player.load_dotlottie_data(data).unwrap();
        render_first_frame(&mut player);
        assert!(
            player.pixels().iter().any(|&px| px != 0),
            "container image should render through the resolver"
        );
    }

    #[cfg(feature = "dotlottie")]
    #[test]
    fn container_font_renders_via_resolver() {
        let mut player = Player::new();
        player
            .set_sw_target(256, 256, ColorSpace::ABGR8888)
            .unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/elapsed_time.lottie");
        player.load_dotlottie_data(data).unwrap();
        render_first_frame(&mut player);
        assert!(
            player.pixels().iter().any(|&px| px != 0),
            "text with container font should render"
        );
    }

    #[test]
    fn without_resolver_remote_image_renders_missing_placeholder() {
        let mut player = Player::new();
        player
            .set_sw_target(128, 128, ColorSpace::ABGR8888)
            .unwrap();
        player.load_animation_data(EXTERNAL_ASSETS_JSON).unwrap();
        render_first_frame(&mut player);
        assert!(
            player.pixels().iter().any(|&px| px != 0),
            "unresolved remote image should render the missing-image placeholder"
        );
        assert!(
            player
                .pixels()
                .iter()
                .filter(|&&px| px != 0)
                .all(|&px| (px & 0xFF) == ((px >> 8) & 0xFF) && (px & 0xFF) == ((px >> 16) & 0xFF)),
            "placeholder pixels should be neutral gray"
        );
    }
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod image_slot_tests {
    use crate::{ColorSpace, ImageSlot, Player};

    static RED_PNG: &[u8] = include_bytes!("../assets/images/red.png");
    static BLUE_PNG: &[u8] = include_bytes!("../assets/images/blue.png");

    const SIZE: u32 = 100;

    /// One image layer filling the canvas, its asset slotted as `logo` and
    /// served by the resolver.
    fn animation(width_height: &str) -> String {
        format!(
            r#"{{"v":"5.7.4","fr":60,"ip":0,"op":60,"w":100,"h":100,
            "assets":[{{"id":"img","sid":"logo",{width_height}"u":"","p":"blue.png","e":0}}],
            "layers":[{{"ddd":0,"ind":1,"ty":2,"nm":"img","refId":"img",
            "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[50,50,0]}},
            "a":{{"a":0,"k":[50,50,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
            "ip":0,"op":60,"st":0}}]}}"#
        )
    }

    fn center(buffer: &[u32]) -> u32 {
        buffer[(SIZE * SIZE / 2 + SIZE / 2) as usize]
    }

    fn render(json: &str, slot: Option<ImageSlot>) -> u32 {
        let mut player = Player::new();
        player
            .set_sw_target(SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player.set_asset_resolver(|src: &str| match src {
            s if s.ends_with("blue.png") => Some(BLUE_PNG.to_vec()),
            s if s.ends_with("red.png") => Some(RED_PNG.to_vec()),
            _ => None,
        });
        player.load_animation_data(json).unwrap();
        if let Some(slot) = slot {
            player.set_image_slot("logo", slot).unwrap();
        }
        let _ = player.set_frame(0.0);
        let _ = player.render();

        center(player.pixels())
    }

    #[test]
    fn resetting_a_slot_between_overrides_restores_the_original() {
        let json = animation(r#""w":100,"h":100,"#);
        let mut player = Player::new();
        player
            .set_sw_target(SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player.set_asset_resolver(|src: &str| match src {
            s if s.ends_with("blue.png") => Some(BLUE_PNG.to_vec()),
            s if s.ends_with("red.png") => Some(RED_PNG.to_vec()),
            _ => None,
        });
        player.load_animation_data(json.as_str()).unwrap();

        let frame = |player: &mut Player| {
            let _ = player.set_frame(0.0);
            let _ = player.render();
        };

        frame(&mut player);
        let original = center(player.pixels());

        player
            .set_image_slot("logo", ImageSlot::from_src("red.png".to_string()))
            .unwrap();
        frame(&mut player);
        let overridden = center(player.pixels());

        player.reset_slot("logo").unwrap();
        frame(&mut player);
        let restored = center(player.pixels());

        assert_ne!(original, overridden, "the override takes effect");
        assert_eq!(original, restored, "resetting brings back the first asset");
    }

    #[test]
    fn overriding_an_image_slot_re_resolves_the_asset() {
        let json = animation(r#""w":100,"h":100,"#);
        let blue = render(&json, None);
        let red = render(&json, Some(ImageSlot::from_src("red.png".to_string())));

        assert_ne!(blue, 0, "the slotted image renders before any override");
        assert_ne!(red, 0, "an overridden slot re-runs the asset resolver");
        assert_ne!(blue, red, "the override replaces the rendered image");
    }

    #[test]
    fn an_override_keeps_the_dimensions_of_the_asset_it_replaces() {
        let json = animation(r#""w":100,"h":100,"#);
        let corner = {
            let mut player = Player::new();
            player
                .set_sw_target(SIZE, SIZE, ColorSpace::ABGR8888)
                .unwrap();
            player.set_asset_resolver(|_: &str| Some(RED_PNG.to_vec()));
            player.load_animation_data(json.as_str()).unwrap();
            player
                .set_image_slot("logo", ImageSlot::from_src("red.png".to_string()))
                .unwrap();
            let _ = player.set_frame(0.0);
            player.render().unwrap();
            player.pixels()[(SIZE * (SIZE - 2) + SIZE - 2) as usize]
        };

        assert_ne!(
            corner, 0,
            "an 8x8 replacement is stretched over the 100x100 asset box"
        );
    }
}

#[cfg(test)]
#[cfg(all(feature = "tvg", feature = "dotlottie", feature = "audio"))]
mod audio_render_tests {
    use crate::{ColorSpace, Player};

    /// A dotLottie with audio loads, renders, and drives the audio manager.
    #[test]
    fn renders_dotlottie_with_audio_and_resolves_layers() {
        let mut player = Player::new();
        player
            .set_sw_target(512, 512, ColorSpace::ABGR8888)
            .unwrap();

        let data = include_bytes!("../assets/animations/dotlottie/v2/happy_birthday_audio.lottie");
        assert!(
            player.load_dotlottie_data(data).is_ok(),
            "audio dotLottie loads"
        );
        assert!(player.total_frames() > 0.0, "animation has frames");

        player.set_loop(true);
        player.set_autoplay(true);

        let mut rendered_any = false;
        for _ in 0..20 {
            if player.tick(1000.0 / 60.0).unwrap_or(false) {
                rendered_any = true;
            }
        }
        assert!(rendered_any, "at least one frame rendered");
        assert!(
            player.audio_active_count() > 0,
            "audio resolver should mark layers active during playback"
        );
    }

    /// One layer per format; only the formats this build enables resolve.
    #[test]
    fn resolves_enabled_audio_formats() {
        let mut player = Player::new();
        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();

        let data = include_bytes!("../assets/animations/dotlottie/v2/audio_formats.lottie");
        assert!(player.load_dotlottie_data(data).is_ok());
        player.play().unwrap();
        for _ in 0..5 {
            let _ = player.tick(1000.0 / 60.0);
        }

        let enabled = [
            true,
            cfg!(feature = "audio-wav"),
            cfg!(feature = "audio-flac"),
            cfg!(feature = "audio-ogg"),
            cfg!(feature = "audio-m4a"),
        ];
        let expected = enabled.iter().filter(|&&on| on).count();
        assert_eq!(player.audio_active_count(), expected);
    }

    fn loaded_audio_player() -> Player {
        let mut player = Player::new();
        player
            .set_sw_target(512, 512, ColorSpace::ABGR8888)
            .unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/happy_birthday_audio.lottie");
        assert!(player.load_dotlottie_data(data).is_ok());
        player.set_loop(true);
        player
    }

    fn tick_some(player: &mut Player) {
        for _ in 0..20 {
            let _ = player.tick(1000.0 / 60.0);
        }
    }

    /// The example's X→P flow: after stop, audio must restart on the next play.
    #[test]
    fn audio_restarts_after_stop_then_play() {
        let mut player = loaded_audio_player();

        player.play().unwrap();
        tick_some(&mut player);
        assert!(
            player.audio_active_count() > 0,
            "audio active on first play"
        );

        player.stop().unwrap();

        player.play().unwrap();
        tick_some(&mut player);
        assert!(
            player.audio_active_count() > 0,
            "audio must re-activate after stop -> play"
        );
    }

    /// Seeking into the middle of active clips must land on the same audio
    /// positions as entering that frame directly (the segment-start bug).
    #[test]
    fn seek_matches_direct_entry_offsets() {
        let mut seeked = loaded_audio_player();
        seeked.play().unwrap();
        // A first tick renders near frame 0 and activates early layers.
        assert!(seeked.tick(1000.0 / 60.0).unwrap());
        seeked.set_frame(100.0).unwrap();
        seeked.render().unwrap();
        let mut via_seek = seeked.audio_layer_offsets();

        let mut direct = loaded_audio_player();
        direct.play().unwrap();
        direct.set_frame(100.0).unwrap();
        direct.render().unwrap(); // first activation happens at frame 100
        let mut via_direct = direct.audio_layer_offsets();

        via_seek.sort_by(f32::total_cmp);
        via_direct.sort_by(f32::total_cmp);
        assert_eq!(via_seek.len(), via_direct.len());
        assert!(!via_seek.is_empty(), "audio active at frame 100");
        for (s, d) in via_seek.iter().zip(&via_direct) {
            assert!(
                (s - d).abs() < 0.02,
                "seeked offset {s} must match direct-entry offset {d}"
            );
        }
    }

    /// `set_speed` must reach the audio manager, before and after load.
    #[test]
    fn speed_propagates_to_audio() {
        let mut player = Player::new();
        player
            .set_sw_target(512, 512, ColorSpace::ABGR8888)
            .unwrap();
        player.set_speed(2.0);

        let data = include_bytes!("../assets/animations/dotlottie/v2/happy_birthday_audio.lottie");
        assert!(player.load_dotlottie_data(data).is_ok());
        assert_eq!(player.audio_rate(), 2.0, "pre-load speed applied on load");

        player.set_speed(0.5);
        assert_eq!(player.audio_rate(), 0.5, "post-load speed applied");
    }

    /// Reverse playback suspends audio; returning to forward resumes it.
    #[test]
    fn reverse_direction_suspends_audio() {
        let mut player = loaded_audio_player();

        assert!(player.audio_is_forward());
        player.set_mode(crate::Mode::Reverse);
        assert!(!player.audio_is_forward(), "reverse suspends audio");
        player.set_mode(crate::Mode::Forward);
        assert!(player.audio_is_forward(), "forward resumes audio");
    }

    /// A loop wrap inside a segment must restart clips at the segment start's
    /// offset, not from the beginning of the clip.
    #[test]
    fn loop_wrap_resyncs_to_segment_start() {
        let mut player = loaded_audio_player();
        // Inside the piano_keys layer range (75..254): its clip offset at the
        // segment start is (90 - 75) / 30 = 0.5s, never 0.
        player
            .set_segment(Some(crate::Segment {
                start: 90.0,
                end: 120.0,
            }))
            .unwrap();

        player.set_frame(90.0).unwrap();
        player.play().unwrap();
        player.render().unwrap();
        let mut at_start = player.audio_layer_offsets();
        assert!(!at_start.is_empty(), "audio active at segment start");

        for _ in 0..500 {
            let _ = player.tick(1000.0 / 60.0);
            if player.current_loop_count() > 0 {
                break;
            }
        }
        assert!(player.current_loop_count() > 0, "segment looped");

        let mut after_wrap = player.audio_layer_offsets();
        at_start.sort_by(f32::total_cmp);
        after_wrap.sort_by(f32::total_cmp);
        assert_eq!(at_start.len(), after_wrap.len());
        for (s, w) in at_start.iter().zip(&after_wrap) {
            assert!(
                (s - w).abs() < 0.1,
                "post-wrap offset {w} must match segment-start offset {s}"
            );
        }
    }

    /// The example's S→P flow: pause keeps the active set so resume continues.
    #[test]
    fn audio_survives_pause_resume() {
        let mut player = loaded_audio_player();

        player.play().unwrap();
        tick_some(&mut player);
        let active = player.audio_active_count();
        assert!(active > 0, "audio active while playing");

        player.pause().unwrap();
        assert_eq!(
            player.audio_active_count(),
            active,
            "pause retains the active set"
        );

        player.play().unwrap();
        tick_some(&mut player);
        assert!(
            player.audio_active_count() > 0,
            "audio still active after resume"
        );
    }

    /// Stop rewinds to the start; the next play must hand every layer that is
    /// active there back to the player, not just keep it in the active set.
    #[test]
    fn stop_then_play_restarts_every_active_clip() {
        let mut player = loaded_audio_player();

        player.play().unwrap();
        for _ in 0..200 {
            let _ = player.tick(1000.0 / 60.0);
        }
        assert!(
            player.audio_started_count() > 0,
            "clips play during playback"
        );

        player.stop().unwrap();
        assert_eq!(player.audio_started_count(), 0, "stop halts every clip");

        player.play().unwrap();
        tick_some(&mut player);
        assert_eq!(
            player.audio_started_count(),
            player.audio_active_count(),
            "every active layer plays again after stop then play"
        );
        assert!(player.audio_started_count() > 0);
    }

    // Start frames that leave the clip anchor a few ulps past 0.
    const OFF_GRID_FRAMES: [f32; 5] = [0.4, 1.2, 3.012, 5.471, 24.12];

    /// A player whose full-span audio layers first activate at `frame`.
    fn full_span_audio_player(frame: f32) -> Player {
        let mut player = Player::new();
        player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/audio_formats.lottie");
        assert!(player.load_dotlottie_data(data).is_ok());
        player.set_loop(true);
        player.set_frame(frame).unwrap();
        player.play().unwrap();
        player.render().unwrap();
        assert!(player.audio_started_count() > 0, "clips play at {frame}");
        player
    }

    fn assert_all_clips_playing(player: &Player, what: &str) {
        assert!(player.audio_active_count() > 0, "{what}");
        assert_eq!(
            player.audio_started_count(),
            player.audio_active_count(),
            "{what}"
        );
    }

    /// A layer spanning the whole animation is never re-announced, so the loop
    /// wrap alone must replay it, whatever frame it first activated on.
    #[test]
    fn full_span_audio_replays_on_loop() {
        for frame in OFF_GRID_FRAMES {
            let mut player = full_span_audio_player(frame);

            for _ in 0..200 {
                let _ = player.tick(1000.0 / 60.0);
                if player.current_loop_count() > 0 {
                    break;
                }
            }
            assert!(player.current_loop_count() > 0, "looped");
            assert_all_clips_playing(&player, &format!("replays on loop (from {frame})"));
        }
    }

    #[test]
    fn full_span_audio_replays_after_seek_to_start() {
        for frame in OFF_GRID_FRAMES {
            let mut player = full_span_audio_player(frame);

            player.set_frame(0.0).unwrap();
            assert_all_clips_playing(&player, &format!("replays after seek (from {frame})"));
        }
    }

    #[test]
    fn full_span_audio_replays_after_stop_then_play() {
        for frame in OFF_GRID_FRAMES {
            let mut player = full_span_audio_player(frame);

            player.stop().unwrap();
            player.play().unwrap();
            assert_all_clips_playing(&player, &format!("replays after stop (from {frame})"));
        }
    }
}
