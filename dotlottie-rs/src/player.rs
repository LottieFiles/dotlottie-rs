use std::ffi::{CStr, CString};
use std::{fs, mem};

#[cfg(feature = "audio")]
use crate::audio::AudioManager;
use crate::event_queue::EventQueue;
#[cfg(feature = "state-machines")]
use crate::state_machine::{Error as StateMachineEngineError, StateMachineEngine};
use crate::{
    layout::Layout,
    renderer::{Error as LottieRendererError, LottieRenderer},
    tween::{TweenState, TweenStatus},
    Marker,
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
}

impl From<LottieRendererError> for Error {
    fn from(err: LottieRendererError) -> Self {
        match err {
            LottieRendererError::InvalidArgument | LottieRendererError::InvalidColor => {
                Error::InvalidParameter
            }
            LottieRendererError::AnimationNotLoaded => Error::AnimationNotLoaded,
            _ => Error::Unknown,
        }
    }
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

/// User-provided resolver for assets outside the dotLottie container.
type UserAssetResolver = Rc<dyn Fn(&str) -> Option<Vec<u8>>>;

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

pub struct Player {
    pub(crate) renderer: Box<dyn LottieRenderer>,
    state: State,
    tween_outcome: Option<TweenOutcome>,
    elapsed_frames: f32,
    current_loop_count: u32,
    #[cfg(feature = "dotlottie")]
    dotlottie_manager: Option<DotLottieManager>,
    #[cfg(feature = "audio")]
    audio: Option<Rc<RefCell<AudioManager>>>,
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
    #[cfg(feature = "script")]
    script: Option<Box<crate::script::Script>>,
    // The loops and completion of the main animation the script is yet to hear of.
    #[cfg(feature = "script")]
    pub(crate) script_playback: Vec<crate::scene::PlaybackEvent>,
    #[cfg(feature = "script")]
    script_limits: crate::script::Limits,
    // What the last event handed to C points at.
    #[cfg(all(feature = "script", feature = "c_api"))]
    pub(crate) script_event_text: CString,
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
        Self::with_renderer(crate::TvgRenderer::new(0))
    }

    #[cfg(feature = "tvg")]
    pub fn with_threads(threads: u32) -> Self {
        Self::with_renderer(crate::TvgRenderer::new(threads))
    }

    #[cfg(feature = "tvg")]
    pub fn load_font(name: &str, data: &[u8]) -> Result<()> {
        use crate::renderer::Renderer;
        crate::TvgRenderer::load_font(name, data).map_err(|_| Error::Unknown)
    }

    #[cfg(feature = "tvg")]
    pub fn unload_font(name: &str) -> Result<()> {
        use crate::renderer::Renderer;
        crate::TvgRenderer::unload_font(name).map_err(|_| Error::Unknown)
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

    /// The scene graph drawn above the animation, in composition units.
    #[cfg(feature = "scene")]
    pub fn scene(&self) -> Option<&crate::scene::Scene> {
        self.renderer.scene()
    }

    #[cfg(feature = "scene")]
    pub fn scene_mut(&mut self) -> Option<&mut crate::scene::Scene> {
        self.renderer.scene_mut()
    }

    /// Creates a scene node showing the animation `animation_id` of the loaded .lottie.
    #[cfg(all(feature = "scene", feature = "dotlottie"))]
    pub fn scene_animation(
        &mut self,
        animation_id: &str,
    ) -> std::result::Result<crate::scene::NodeId, crate::scene::Error> {
        self.scene_animation_sized(animation_id)
            .map(|(node, _)| node)
    }

    /// The node, and how many bytes of animation were read to make it.
    #[cfg(all(feature = "scene", feature = "dotlottie"))]
    pub(crate) fn scene_animation_sized(
        &mut self,
        animation_id: &str,
    ) -> std::result::Result<(crate::scene::NodeId, usize), crate::scene::Error> {
        use crate::scene::Error;

        let data = self
            .dotlottie_manager
            .as_ref()
            .and_then(|manager| manager.get_animation(animation_id).ok())
            .and_then(|data| CString::new(data).ok())
            .ok_or(Error::InvalidData)?;
        let resolver = self.build_asset_resolver();
        #[cfg(feature = "audio")]
        let audio = Some(self.build_audio_lookup());
        #[cfg(not(feature = "audio"))]
        let audio = None;
        let scene = self.renderer.scene_mut().ok_or(Error::Renderer)?;
        let node = scene.animation_from(&data, resolver, audio)?;
        #[cfg(feature = "theming")]
        scene.set_source(node, animation_id)?;
        Ok((node, data.as_bytes().len()))
    }

    /// Loads an audio file of the loaded .lottie by name, such as `pop.mp3`, as
    /// a sound to fire with [`crate::scene::Scene::play_sound`].
    #[cfg(all(feature = "scene", feature = "audio"))]
    pub fn scene_sound(
        &mut self,
        src: &str,
    ) -> std::result::Result<crate::scene::SoundId, crate::scene::Error> {
        use crate::scene::Error;

        let data = (self.build_audio_lookup())(src).ok_or(Error::InvalidData)?;
        self.renderer
            .scene_mut()
            .ok_or(Error::Renderer)?
            .sound_from(data)
    }

    /// Creates a scene node showing an image of the loaded .lottie by name,
    /// such as `logo.png`.
    #[cfg(feature = "scene")]
    pub fn scene_image(
        &mut self,
        src: &str,
    ) -> std::result::Result<crate::scene::NodeId, crate::scene::Error> {
        use crate::scene::Error;

        let data = self
            .build_asset_resolver()
            .and_then(|mut resolve| resolve(src))
            .ok_or(Error::InvalidData)?;
        self.renderer
            .scene_mut()
            .ok_or(Error::Renderer)?
            .image(&data)
    }

    /// Makes a font of the loaded .lottie usable by text nodes under `name`,
    /// its file name with or without the extension.
    #[cfg(all(feature = "scene", feature = "tvg"))]
    pub fn scene_font(&mut self, name: &str) -> std::result::Result<(), crate::scene::Error> {
        use crate::scene::Error;

        let mut resolve = self.build_asset_resolver().ok_or(Error::InvalidData)?;
        let data = [
            name.to_owned(),
            format!("{name}.ttf"),
            format!("{name}.otf"),
        ]
        .iter()
        .find_map(|src| resolve(src))
        .ok_or(Error::InvalidData)?;
        Self::load_font(name, &data).map_err(|_| Error::InvalidData)
    }

    /// Applies the theme `theme_id` of the loaded .lottie to an animation node;
    /// an empty id removes the node's theme.
    #[cfg(all(feature = "scene", feature = "dotlottie", feature = "theming"))]
    pub fn scene_set_theme(
        &mut self,
        node: crate::scene::NodeId,
        theme_id: &str,
    ) -> std::result::Result<(), crate::scene::Error> {
        use crate::scene::Error;

        let scene = self.renderer.scene().ok_or(Error::Renderer)?;
        let source = scene.source(node)?.unwrap_or_default();
        let theme = if theme_id.is_empty() {
            Default::default()
        } else {
            let manager = self.dotlottie_manager.as_ref().ok_or(Error::InvalidData)?;
            let supported = manager
                .manifest()
                .animations
                .iter()
                .find(|animation| animation.id == source)
                .and_then(|animation| animation.themes.as_ref())
                .is_none_or(|themes| themes.iter().any(|id| id == theme_id));
            if !supported {
                return Err(Error::InvalidArgument);
            }
            manager
                .get_theme(theme_id)
                .map_err(|_| Error::InvalidData)?
                .to_slot_types(source)
        };
        self.renderer
            .scene_mut()
            .ok_or(Error::Renderer)?
            .set_theme(node, theme)
    }

    /// Sets what scripts loaded from now on may use.
    #[cfg(feature = "script")]
    pub fn set_script_limits(&mut self, limits: crate::script::Limits) {
        self.script_limits = limits;
    }

    /// Runs the WebAssembly module `wasm` as this player's script, in place of
    /// any other. The script owns the scene: loading and unloading clear it.
    #[cfg(feature = "script")]
    pub fn script_load_data(
        &mut self,
        wasm: &[u8],
    ) -> std::result::Result<(), crate::script::Error> {
        self.script_unload();
        match crate::script::Script::load(self, wasm, self.script_limits) {
            Ok(script) => {
                self.script = Some(Box::new(script));
                Ok(())
            }
            Err(error) => {
                self.clear_scene();
                Err(error)
            }
        }
    }

    /// Runs the script `script_id` of the loaded .lottie.
    #[cfg(feature = "script")]
    pub fn script_load(
        &mut self,
        script_id: &str,
    ) -> std::result::Result<(), crate::script::Error> {
        let wasm = self
            .dotlottie_manager
            .as_ref()
            .and_then(|manager| manager.get_script(script_id).ok())
            .ok_or(crate::script::Error::NotFound)?;
        self.script_load_data(&wasm)
    }

    #[cfg(feature = "script")]
    pub fn script_unload(&mut self) {
        if self.script.take().is_some() {
            self.clear_scene();
        }
    }

    #[cfg(feature = "script")]
    fn clear_scene(&mut self) {
        if let Some(scene) = self.renderer.scene_mut() {
            scene.clear();
        }
    }

    #[cfg(feature = "script")]
    pub fn script_is_loaded(&self) -> bool {
        self.script.is_some()
    }

    /// Why the loaded script stopped running, if it did.
    #[cfg(feature = "script")]
    pub fn script_error(&self) -> Option<crate::script::Error> {
        self.script.as_ref().and_then(|script| script.stopped())
    }

    /// How much of its budget the script's last update used: about the
    /// number of instructions it ran, whatever the machine.
    #[cfg(feature = "script")]
    pub fn script_work(&self) -> u64 {
        self.script.as_ref().map_or(0, |script| script.spent())
    }

    /// The next message, log line or failure reported by the script.
    #[cfg(feature = "script")]
    pub fn script_poll_event(&mut self) -> Option<crate::script::ScriptEvent> {
        self.script.as_mut().and_then(|script| script.poll_event())
    }

    /// Tells the script a key went down or up. `key` names it as the web's
    /// `KeyboardEvent.key` does: `"a"`, `" "`, `"Enter"`, `"ArrowLeft"`.
    #[cfg(feature = "script")]
    pub fn script_key(&mut self, down: bool, key: &str) {
        self.with_script(|script, player| script.key(player, down, key));
    }

    #[cfg(all(feature = "script", feature = "state-machines"))]
    pub(crate) fn script_machine_commands(&mut self) -> Vec<crate::script::MachineCommand> {
        self.script
            .as_mut()
            .map(|script| script.machine_commands())
            .unwrap_or_default()
    }

    #[cfg(all(feature = "script", feature = "state-machines"))]
    pub(crate) fn script_hear_machine(&mut self, event: crate::script::MachineEvent, text: &str) {
        if let Some(script) = self.script.as_mut() {
            script.hear_machine(event, text);
        }
    }

    /// Tells the script about a pointer at `x`, `y` in canvas pixels. `id`
    /// tells apart the fingers of a multi-touch gesture.
    #[cfg(feature = "script")]
    pub fn script_pointer(&mut self, kind: crate::script::PointerKind, x: f32, y: f32, id: u32) {
        let Some((x, y)) = self
            .renderer
            .scene()
            .and_then(|scene| scene.view().inverse())
            .map(|to_stage| to_stage.apply(x, y))
        else {
            return;
        };
        self.with_script(|script, player| script.pointer(player, kind, x, y, id));
    }

    /// Hands `message` to the script.
    #[cfg(feature = "script")]
    pub fn script_send(&mut self, message: &str) {
        self.with_script(|script, player| script.message(player, message.as_bytes()));
    }

    // The script is out of the player while it runs, so what it calls back
    // into never finds itself.
    #[cfg(feature = "script")]
    fn with_script(&mut self, call: impl FnOnce(&mut crate::script::Script, &mut Player)) {
        if let Some(mut script) = self.script.take() {
            call(&mut script, self);
            self.script = Some(script);
        }
    }

    fn build_asset_resolver(&self) -> Option<crate::renderer::AssetResolver> {
        #[cfg(feature = "dotlottie")]
        let store = self.dotlottie_manager.as_ref().map(|dm| dm.assets());
        #[cfg(feature = "dotlottie")]
        let has_container = store.is_some();
        #[cfg(not(feature = "dotlottie"))]
        let has_container = false;

        let user = self.asset_resolver.clone();
        if !has_container && user.is_none() {
            return None;
        }

        Some(Box::new(move |src: &str| {
            #[cfg(feature = "dotlottie")]
            if let Some(store) = &store {
                if let Some(bytes) = store.get(src) {
                    return Some(bytes);
                }
            }
            user.as_ref().and_then(|resolver| resolver(src))
        }))
    }

    pub fn with_renderer<R: Renderer>(renderer: R) -> Self {
        Player {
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
            asset_resolver: None,
            direction: Direction::Forward,
            active_marker: None,
            #[cfg(feature = "state-machines")]
            state_machine_id: None,
            #[cfg(feature = "script")]
            script: None,
            #[cfg(feature = "script")]
            script_playback: Vec::new(),
            #[cfg(feature = "script")]
            script_limits: Default::default(),
            #[cfg(all(feature = "script", feature = "c_api"))]
            script_event_text: CString::default(),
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
        if let Some(am) = &self.audio {
            am.borrow_mut().set_volume(volume);
        }
        #[cfg(feature = "scene")]
        if let Some(scene) = self.renderer.scene_mut() {
            scene.set_master_volume(volume);
        }
    }

    #[cfg(feature = "audio")]
    pub fn audio_volume(&self) -> f32 {
        self.audio.as_ref().map_or(1.0, |am| am.borrow().volume())
    }

    /// Create the audio manager and attach the renderer's audio resolver.
    #[cfg(feature = "audio")]
    fn setup_audio(&mut self) {
        let volume = self.audio_volume();
        let lookup = self.build_audio_lookup();
        self.audio = Some(Rc::new(RefCell::new(AudioManager::new(lookup))));
        self.attach_audio_resolver();
        if let Some(am) = &self.audio {
            let mut am = am.borrow_mut();
            am.set_rate(self.speed);
            am.set_direction(self.direction == Direction::Forward);
            am.set_volume(volume);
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

        // Standing where the first leg of a bounce ends, with nothing played.
        let at_far_edge = match (self.mode, self.direction) {
            (Mode::ReverseBounce, Direction::Reverse) => self.current_frame() <= self.start_frame(),
            (Mode::Bounce, Direction::Forward) => self.current_frame() >= self.end_frame(),
            _ => false,
        };
        if (self.is_complete() || at_far_edge) && matches!(self.state, State::Stopped) {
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
            // A frame outside a segment set since must not count as time to wait.
            let frame = self
                .current_frame()
                .clamp(self.start_frame(), self.end_frame());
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
        #[cfg(feature = "script")]
        self.tell_script(crate::scene::PlaybackEvent::Complete);
    }

    #[cfg(feature = "script")]
    fn tell_script(&mut self, event: crate::scene::PlaybackEvent) {
        if self.script.is_some() && self.script_playback.len() < 256 {
            self.script_playback.push(event);
        }
    }

    pub fn emit_on_loop(&mut self) {
        self.completion_event = CompletionEvent::LoopCompleted;
        self.event_queue.push(PlayerEvent::Loop {
            loop_count: self.current_loop_count(),
        });
        #[cfg(feature = "script")]
        self.tell_script(crate::scene::PlaybackEvent::Loop(self.current_loop_count()));
    }

    pub fn render(&mut self) -> Result<()> {
        self.renderer.render()?;

        let frame_no = self.current_frame();

        self.event_queue.push(PlayerEvent::Render { frame_no });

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

    pub fn animation_size(&self) -> Vec<f32> {
        vec![
            self.renderer.picture_width(),
            self.renderer.picture_height(),
        ]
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
        self.renderer
            .set_background(color)
            .map_err(|_| Error::Unknown)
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
        self.renderer.segment().map_err(|_| Error::Unknown)
    }

    /// Set software rendering target using a safe Rust slice.
    ///
    /// `stride` is the number of pixels between the start of consecutive rows.
    /// Pass `width` when the buffer holds only this target. A larger stride
    /// targets a region of a wider buffer that starts at `buffer[0]`, so
    /// several players can draw into separate regions of one buffer. The
    /// buffer must hold at least `stride * (height - 1) + width` pixels.
    ///
    /// # Returns
    /// `Err(InvalidParameter)` if `width` exceeds `stride` or the buffer is too
    /// small, `Err` on setup failure.
    pub fn set_sw_target(
        &mut self,
        buffer: &mut [u32],
        stride: u32,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<()> {
        if crate::renderer::sw_target_len(stride, width, height)
            .is_none_or(|len| buffer.len() < len)
        {
            return Err(Error::InvalidParameter);
        }

        self.renderer
            .set_sw_target(buffer, stride, width, height, color_space)?;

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

    /// Set WebGPU rendering target.
    ///
    /// All WebGPU objects must remain valid while the player is using them.
    #[allow(clippy::too_many_arguments)]
    pub fn set_wg_target<
        D: crate::renderer::WgpuDevice,
        I: crate::renderer::WgpuInstance,
        T: crate::renderer::WgpuTarget,
    >(
        &mut self,
        device: &D,
        instance: &I,
        target: &T,
        width: u32,
        height: u32,
        target_type: crate::renderer::WgpuTargetType,
    ) -> Result<()> {
        self.renderer
            .set_wg_target(device, instance, target, width, height, target_type)?;
        Ok(())
    }

    fn load_animation_common<F>(&mut self, loader: F) -> Result<()>
    where
        F: FnOnce(&mut dyn LottieRenderer) -> std::result::Result<(), LottieRendererError>,
    {
        self.end_tween(TweenOutcome::Cancelled);
        self.state = State::Idle;
        self.elapsed_frames = 0.0;
        self.current_loop_count = 0;

        let loaded = loader(&mut *self.renderer).is_ok();

        if self.renderer.set_layout(&self.layout).is_err() || !loaded {
            return Err(Error::Unknown);
        }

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

    pub fn load_animation_data(&mut self, animation_data: &CStr) -> Result<()> {
        #[cfg(feature = "script")]
        self.script_unload();
        #[cfg(feature = "dotlottie")]
        {
            self.dotlottie_manager = None;
            self.animation_id = None;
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
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }
        let result = (|| {
            let path_str = file_path.to_str().map_err(|_| Error::InvalidParameter)?;
            let data = fs::read_to_string(path_str).map_err(|_| Error::InvalidParameter)?;
            let c_data = CString::new(data).map_err(|_| Error::InvalidParameter)?;

            self.load_animation_data(&c_data)
        })();

        result.inspect_err(|_| {
            self.event_queue.push(PlayerEvent::LoadError);
        })
    }

    #[cfg(feature = "dotlottie")]
    pub fn load_dotlottie_data(&mut self, file_data: &[u8]) -> Result<()> {
        #[cfg(feature = "script")]
        self.script_unload();
        #[cfg(feature = "dotlottie")]
        {
            self.animation_id = None;
        }
        #[cfg(feature = "theming")]
        {
            self.theme_id = None;
        }
        let manager = DotLottieManager::new(file_data).map_err(|_| Error::Unknown)?;

        let (active_animation, active_animation_id) =
            if let Some(anim_id) = self.animation_id.as_deref().and_then(|c| c.to_str().ok()) {
                (manager.get_animation(anim_id), self.animation_id.clone())
            } else {
                (
                    manager.get_active_animation(),
                    CString::new(manager.active_animation_id()).ok(),
                )
            };

        let animation_data = active_animation.map_err(|_| Error::Unknown)?;

        let animation_data_cstr = CString::new(animation_data).map_err(|_| Error::Unknown)?;

        self.dotlottie_manager = Some(manager);

        let resolver = self.build_asset_resolver();
        let result = self.load_animation_common(move |renderer| {
            renderer.load_data(&animation_data_cstr, resolver)
        });

        if result.is_ok() {
            self.animation_id = active_animation_id;

            #[cfg(feature = "audio")]
            self.setup_audio();

            self.event_queue.push(PlayerEvent::Load);

            if self.autoplay {
                let _ = self.play();
            }

            #[cfg(feature = "script")]
            self.run_initial_script();
        } else {
            self.event_queue.push(PlayerEvent::LoadError);
        }

        Ok(())
    }

    // The script a .lottie names as its first runs as the file opens.
    #[cfg(feature = "script")]
    fn run_initial_script(&mut self) {
        let initial = self
            .dotlottie_manager
            .as_ref()
            .and_then(|manager| manager.manifest().initial.as_ref())
            .and_then(|initial| initial.script.clone());
        if let Some(script_id) = initial {
            let _ = self.script_load(&script_id);
        }
    }

    #[cfg(feature = "dotlottie")]
    pub fn load_animation(&mut self, animation_id: &CStr) -> Result<()> {
        let anim_id_str = animation_id.to_str().map_err(|_| Error::InvalidParameter)?;

        if let Some(manager) = &mut self.dotlottie_manager {
            #[cfg(feature = "theming")]
            let saved_theme_id = self.theme_id.clone();

            let lookup_id = if anim_id_str.is_empty() {
                manager.active_animation_id()
            } else {
                anim_id_str.to_string()
            };
            let animation_data = manager.get_animation(&lookup_id);

            let result = match animation_data {
                Ok(animation_data) => {
                    let animation_data_cstr =
                        CString::new(animation_data).expect("Failed to create CString");
                    let resolver = self.build_asset_resolver();
                    self.load_animation_common(move |renderer| {
                        renderer.load_data(&animation_data_cstr, resolver)
                    })
                }
                Err(_error) => Err(Error::Unknown),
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
            Err(Error::Unknown)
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
            .unwrap_or(Err(Error::Unknown));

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

        #[cfg(feature = "script")]
        self.with_script(|script, player| script.update(player, dt / 1000.0));

        #[cfg(feature = "scene")]
        if let Some(scene) = self.renderer.scene_mut() {
            scene.advance(dt);
        }

        if matches!(self.state, State::Tweening { .. }) {
            match self.tween_advance(dt) {
                Ok(_) => {
                    self.render()?;
                    Ok(true)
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
            Ok(true)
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
#[cfg(feature = "tvg")]
mod asset_resolver_tests {
    use crate::{ColorSpace, Player};
    use std::ffi::CString;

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
        let mut buffer = vec![0u32; 128 * 128];
        player
            .set_sw_target(&mut buffer, 128, 128, 128, ColorSpace::ABGR8888)
            .unwrap();
        player
            .set_asset_resolver(|src: &str| src.starts_with("https://").then(|| RED_PNG.to_vec()));
        let data = CString::new(EXTERNAL_ASSETS_JSON).unwrap();
        player.load_animation_data(&data).unwrap();
        render_first_frame(&mut player);
        assert!(
            buffer.iter().any(|&px| px != 0),
            "resolver-supplied remote image should render"
        );
    }

    #[cfg(feature = "dotlottie")]
    #[test]
    fn container_image_renders_via_resolver() {
        let mut player = Player::new();
        let mut buffer = vec![0u32; 256 * 256];
        player
            .set_sw_target(&mut buffer, 256, 256, 256, ColorSpace::ABGR8888)
            .unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/image.lottie");
        player.load_dotlottie_data(data).unwrap();
        render_first_frame(&mut player);
        assert!(
            buffer.iter().any(|&px| px != 0),
            "container image should render through the resolver"
        );
    }

    #[cfg(feature = "dotlottie")]
    #[test]
    fn container_font_renders_via_resolver() {
        let mut player = Player::new();
        let mut buffer = vec![0u32; 256 * 256];
        player
            .set_sw_target(&mut buffer, 256, 256, 256, ColorSpace::ABGR8888)
            .unwrap();
        let data = include_bytes!("../assets/animations/dotlottie/v2/elapsed_time.lottie");
        player.load_dotlottie_data(data).unwrap();
        render_first_frame(&mut player);
        assert!(
            buffer.iter().any(|&px| px != 0),
            "text with container font should render"
        );
    }

    #[test]
    fn without_resolver_remote_image_renders_missing_placeholder() {
        let mut player = Player::new();
        let mut buffer = vec![0u32; 128 * 128];
        player
            .set_sw_target(&mut buffer, 128, 128, 128, ColorSpace::ABGR8888)
            .unwrap();
        let data = CString::new(EXTERNAL_ASSETS_JSON).unwrap();
        player.load_animation_data(&data).unwrap();
        render_first_frame(&mut player);
        assert!(
            buffer.iter().any(|&px| px != 0),
            "unresolved remote image should render the missing-image placeholder"
        );
        assert!(
            buffer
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
    use std::ffi::CString;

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
        let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
        player
            .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player.set_asset_resolver(|src: &str| match src {
            s if s.ends_with("blue.png") => Some(BLUE_PNG.to_vec()),
            s if s.ends_with("red.png") => Some(RED_PNG.to_vec()),
            _ => None,
        });
        player
            .load_animation_data(&CString::new(json).unwrap())
            .unwrap();
        if let Some(slot) = slot {
            player.set_image_slot("logo", slot).unwrap();
        }
        let _ = player.set_frame(0.0);
        let _ = player.render();

        center(&buffer)
    }

    #[test]
    fn resetting_a_slot_between_overrides_restores_the_original() {
        let json = animation(r#""w":100,"h":100,"#);
        let mut player = Player::new();
        let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
        player
            .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player.set_asset_resolver(|src: &str| match src {
            s if s.ends_with("blue.png") => Some(BLUE_PNG.to_vec()),
            s if s.ends_with("red.png") => Some(RED_PNG.to_vec()),
            _ => None,
        });
        player
            .load_animation_data(&CString::new(json.as_str()).unwrap())
            .unwrap();

        let frame = |player: &mut Player| {
            let _ = player.set_frame(0.0);
            let _ = player.render();
        };

        frame(&mut player);
        let original = center(&buffer);

        player
            .set_image_slot("logo", ImageSlot::from_src("red.png".to_string()))
            .unwrap();
        frame(&mut player);
        let overridden = center(&buffer);

        player.reset_slot("logo").unwrap();
        frame(&mut player);
        let restored = center(&buffer);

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
            let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
            player
                .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
                .unwrap();
            player.set_asset_resolver(|_: &str| Some(RED_PNG.to_vec()));
            player
                .load_animation_data(&CString::new(json.as_str()).unwrap())
                .unwrap();
            player
                .set_image_slot("logo", ImageSlot::from_src("red.png".to_string()))
                .unwrap();
            let _ = player.set_frame(0.0);
            player.render().unwrap();
            buffer[(SIZE * (SIZE - 2) + SIZE - 2) as usize]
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
        let mut buffer = vec![0u32; 512 * 512];
        player
            .set_sw_target(&mut buffer, 512, 512, 512, ColorSpace::ABGR8888)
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
        let mut buffer = vec![0u32; 64 * 64];
        player
            .set_sw_target(&mut buffer, 64, 64, 64, ColorSpace::ABGR8888)
            .unwrap();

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

    fn loaded_audio_player(buffer: &mut [u32]) -> Player {
        let mut player = Player::new();
        player
            .set_sw_target(buffer, 512, 512, 512, ColorSpace::ABGR8888)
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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = loaded_audio_player(&mut buffer);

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
        let mut buffer1 = vec![0u32; 512 * 512];
        let mut seeked = loaded_audio_player(&mut buffer1);
        seeked.play().unwrap();
        // A first tick renders near frame 0 and activates early layers.
        assert!(seeked.tick(1000.0 / 60.0).unwrap());
        seeked.set_frame(100.0).unwrap();
        seeked.render().unwrap();
        let mut via_seek = seeked.audio_layer_offsets();

        let mut buffer2 = vec![0u32; 512 * 512];
        let mut direct = loaded_audio_player(&mut buffer2);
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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = Player::new();
        player
            .set_sw_target(&mut buffer, 512, 512, 512, ColorSpace::ABGR8888)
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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = loaded_audio_player(&mut buffer);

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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = loaded_audio_player(&mut buffer);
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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = loaded_audio_player(&mut buffer);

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
        let mut buffer = vec![0u32; 512 * 512];
        let mut player = loaded_audio_player(&mut buffer);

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
    fn full_span_audio_player(buffer: &mut [u32], frame: f32) -> Player {
        let mut player = Player::new();
        player
            .set_sw_target(buffer, 64, 64, 64, ColorSpace::ABGR8888)
            .unwrap();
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
            let mut buffer = vec![0u32; 64 * 64];
            let mut player = full_span_audio_player(&mut buffer, frame);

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
            let mut buffer = vec![0u32; 64 * 64];
            let mut player = full_span_audio_player(&mut buffer, frame);

            player.set_frame(0.0).unwrap();
            assert_all_clips_playing(&player, &format!("replays after seek (from {frame})"));
        }
    }

    #[test]
    fn full_span_audio_replays_after_stop_then_play() {
        for frame in OFF_GRID_FRAMES {
            let mut buffer = vec![0u32; 64 * 64];
            let mut player = full_span_audio_player(&mut buffer, frame);

            player.stop().unwrap();
            player.play().unwrap();
            assert_all_clips_playing(&player, &format!("replays after stop (from {frame})"));
        }
    }
}
