use std::ffi::{CStr, CString};

use rustc_hash::FxHashSet;

pub mod actions;
pub mod definition;
pub mod events;
pub mod inputs;
pub mod interactions;
pub mod security;
pub mod states;
pub mod transitions;

pub use actions::OpenUrlPolicy;

use actions::whitelist::Whitelist;
use definition::{state_machine_parse, StateMachine, StringNumberBool};
use events::{Event, EventKind, StateMachineEvent, StateMachineInternalEvent};
use inputs::{Input, InputManager, InputValue};
use interactions::Interaction;
use security::state_machine_state_check_pipeline;
use states::State;
use transitions::{guard::Guard, Transition, Tween};

use crate::event_queue::EventQueue;
use crate::player::TweenOutcome;
use crate::renderer::Point;
use crate::string::{DotString, DotStringInterner};
use crate::{CompletionEvent, Layout, Mode, Player, Rgba, Segment};

pub(crate) const GLOBAL_INPUT_PREFIX: char = '@';
pub(crate) const ELAPSED_TIME: &str = "@elapsedTime";

const DEFAULT_RNG_SEED: u64 = 0x853c_49e6_748f_ea9b;

#[derive(PartialEq, Debug)]
pub enum StateMachineEngineStatus {
    Running,
    Tweening,
    Stopped,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("{0}")]
    ParsingError(String),
    #[error("failed to create state machine")]
    CreationError,
    #[error("failed to fire event")]
    FireEventError,
    #[error("infinite loop detected")]
    InfiniteLoopError,
    #[error("state machine is not running")]
    NotRunningError,
    #[error("failed to set state")]
    SetStateError,
    #[error("state has multiple guardless transitions")]
    MultipleGuardlessTransitions,
    #[error("duplicate state name")]
    DuplicateStateName,
    #[error("guard compares against an unknown input")]
    InvalidCompareToInput,
    #[error("multiple global states")]
    MultipleGlobalStates,
}

struct PointerData {
    // DotString so comparisons against interned interaction layer names
    // hit the Arc::ptr_eq fast path.
    curr_entered_layer: DotString,
    listened_layers: Vec<(DotString, EventKind)>,
    most_recent_event: Option<Event>,
    pointer_x: f32,
    pointer_y: f32,
}

impl Default for PointerData {
    fn default() -> PointerData {
        PointerData {
            curr_entered_layer: DotString::empty(),
            listened_layers: Vec::new(),
            most_recent_event: None,
            pointer_x: 0.0,
            pointer_y: 0.0,
        }
    }
}

struct TransitionMatch {
    to_state: DotString,
    tween: Tween,
    event_guarded: bool,
}

impl TransitionMatch {
    fn new(transition: &Transition) -> Self {
        Self {
            to_state: transition.to_state.clone(),
            tween: transition.tween,
            event_guarded: transition.contains_event_guard(),
        }
    }
}

pub struct StateMachineEngine<'a> {
    // For restoring the player config after state machine is stopped
    cached_mode: Mode,
    cached_speed: f32,
    cached_loop_animation: bool,
    cached_loop_count: u32,
    cached_autoplay: bool,
    cached_use_frame_interpolation: bool,
    cached_background: Rgba,
    cached_segment: Option<Segment>,
    cached_marker: Option<CString>,
    cached_layout: Layout,

    /* We keep references to the StateMachine's States. */
    /* This prevents duplicating the data inside the engine. */
    pub global_state: Option<State>,
    pub current_state: Option<State>,

    pub status: StateMachineEngineStatus,

    // Open url policy configurations
    pub open_url_requires_user_interaction: bool,
    pub open_url_whitelist: Whitelist,

    pub player: &'a mut Player,

    pub inputs: InputManager,
    curr_event: Option<DotString>,

    // PointerEnter/PointerExit management
    pointer_management: PointerData,

    // Event queues
    pub event_queue: EventQueue<StateMachineEvent, 32>,
    pub internal_event_queue: EventQueue<StateMachineInternalEvent, 8>,

    // Holds current event during polling from C API
    pub current_event: Option<StateMachineEvent>,
    pub current_internal_event: Option<StateMachineInternalEvent>,

    pub(crate) str_interner: DotStringInterner,

    state_machine: StateMachine,

    state_history: Vec<DotString>,
    max_cycle_count: usize,
    current_cycle_count: usize,
    action_mutated_inputs: bool,

    // The state to target once blending has finished
    tween_transition_target_state: Option<State>,
    tween_target_frame: Option<f32>,
    tween_source_exited: bool,

    elapsed_time: f32,
    elapsed_time_states: FxHashSet<DotString>,
    elapsed_time_in_global: bool,

    rng: oorandom::Rand32,
    rng_seed: u64,
}

impl<'a> StateMachineEngine<'a> {
    pub fn new(
        state_machine_definition: &str,
        player: &'a mut Player,
        max_cycle_count: Option<usize>,
    ) -> Result<StateMachineEngine<'a>, Error> {
        Self::from_definition(state_machine_definition, player, max_cycle_count)
    }

    /// Poll for the next state machine event
    ///
    /// Returns Some(event) if an event is available, None if the queue is empty.
    /// Events are removed from the queue when polled.
    pub fn poll_event(&mut self) -> Option<StateMachineEvent> {
        self.event_queue.poll()
    }

    /// Poll for the next internal state machine event
    ///
    /// Returns Some(event) if an event is available, None if the queue is empty.
    /// Internal events are for framework use only.
    pub fn poll_internal_event(&mut self) -> Option<StateMachineInternalEvent> {
        self.internal_event_queue.poll()
    }

    // key: The key of the input
    // value: The value to set the input to
    // run_pipeline: If true, the pipeline will be run after setting the input. This is most likely false if called from an action or during initialization.
    // called_from_action: If true, the input was set from an action. We need this so that action_mutated_inputs is correctly set.
    pub fn set_numeric_input(
        &mut self,
        key: &str,
        value: f32,
        run_pipeline: bool,
        called_from_action: bool,
    ) -> Option<f32> {
        if key.starts_with(GLOBAL_INPUT_PREFIX) {
            return None;
        }

        let ret = self.inputs.set_numeric(key, value);

        if let Some(old_value) = ret {
            self.observe_numeric_input_value_change(key, old_value, value);
        }

        if called_from_action {
            self.action_mutated_inputs = true;
        }

        if run_pipeline {
            let _ = self.run_current_state_pipeline();
        }

        ret
    }

    pub fn get_numeric_input(&self, key: &str) -> Option<f32> {
        if key == ELAPSED_TIME {
            return Some(self.elapsed_time);
        }
        self.inputs.get_numeric(key)
    }

    /// Resolve a `"$input"` / `"@builtin"` numeric reference; anything else is
    /// not a reference.
    pub(crate) fn resolve_numeric_ref(&self, reference: &str) -> Option<f32> {
        if reference.starts_with(GLOBAL_INPUT_PREFIX) {
            self.get_numeric_input(reference)
        } else if reference.starts_with('$') {
            self.get_numeric_input(reference.trim_start_matches('$'))
        } else {
            None
        }
    }

    pub fn set_seed(&mut self, seed: u64) {
        self.rng_seed = seed;
        self.rng = oorandom::Rand32::new(seed);
    }

    pub(crate) fn next_random(&mut self) -> f32 {
        self.rng.rand_float()
    }

    pub fn set_string_input(
        &mut self,
        key: &str,
        value: &str,
        run_pipeline: bool,
        called_from_action: bool,
    ) -> Option<String> {
        if key.starts_with(GLOBAL_INPUT_PREFIX) {
            return None;
        }

        let ret = self.inputs.set_string(key, value.to_string());

        if let Some(ref old_value) = ret {
            self.observe_string_input_value_change(key, old_value, value);
        }

        if called_from_action {
            self.action_mutated_inputs = true;
        }

        if run_pipeline {
            let _ = self.run_current_state_pipeline();
        }

        ret
    }

    pub fn get_string_input(&self, key: &str) -> Option<String> {
        self.inputs.get_string(key).map(Into::into)
    }

    pub fn set_boolean_input(
        &mut self,
        key: &str,
        value: bool,
        run_pipeline: bool,
        called_from_action: bool,
    ) -> Option<bool> {
        if key.starts_with(GLOBAL_INPUT_PREFIX) {
            return None;
        }

        let ret = self.inputs.set_boolean(key, value);

        if let Some(old_value) = ret {
            self.observe_boolean_input_value_change(key, old_value, value);
        }

        if called_from_action {
            self.action_mutated_inputs = true;
        }

        if run_pipeline {
            let _ = self.run_current_state_pipeline();
        }

        ret
    }

    pub fn get_boolean_input(&self, key: &str) -> Option<bool> {
        self.inputs.get_boolean(key)
    }

    pub fn reset_input(&mut self, key: &str, run_pipeline: bool, called_from_action: bool) {
        if self.status == StateMachineEngineStatus::Stopped {
            return;
        }

        if key.starts_with(GLOBAL_INPUT_PREFIX) {
            return;
        }

        if let Some((old, new)) = self.inputs.reset(key) {
            match (old, new) {
                (InputValue::Numeric(old), InputValue::Numeric(new)) => {
                    self.observe_numeric_input_value_change(key, old, new);
                }
                (InputValue::String(old), InputValue::String(new)) => {
                    self.observe_string_input_value_change(key, &old, &new);
                }
                (InputValue::Boolean(old), InputValue::Boolean(new)) => {
                    self.observe_boolean_input_value_change(key, old, new);
                }
                _ => {}
            }
        }

        if called_from_action {
            self.action_mutated_inputs = true;
        }

        if run_pipeline {
            let _ = self.run_current_state_pipeline();
        }
    }

    pub fn fire(&mut self, event: &str, run_pipeline: bool) -> Result<(), Error> {
        if self.inputs.get_event(event).is_some() {
            self.observe_on_input_fired(event);
            self.curr_event = Some(self.str_interner.intern(event));

            // Run pipeline is always false if called from an action
            if run_pipeline {
                let _ = self.run_current_state_pipeline();
            }

            return Ok(());
        }

        Err(Error::FireEventError)
    }

    // Parses the JSON of the state machine definition and creates the states and transitions
    pub fn from_definition(
        sm_definition: &str,
        player: &'a mut Player,
        max_cycle_count: Option<usize>,
    ) -> Result<StateMachineEngine<'a>, Error> {
        let parsed_state_machine = state_machine_parse(sm_definition);
        let mut new_state_machine = StateMachineEngine {
            cached_mode: player.mode(),
            cached_speed: player.speed(),
            cached_loop_animation: player.loop_animation(),
            cached_loop_count: player.current_loop_count(),
            cached_autoplay: player.autoplay(),
            cached_use_frame_interpolation: player.use_frame_interpolation(),
            cached_background: player.background(),
            cached_segment: player.segment().ok(),
            cached_marker: player.active_marker().map(CStr::to_owned),
            cached_layout: player.layout(),
            player, // `player` Moved. Don't use after this point
            global_state: None,
            state_machine: StateMachine::default(),
            current_state: None,
            open_url_requires_user_interaction: false,
            open_url_whitelist: Whitelist::new(),
            inputs: InputManager::new(),
            curr_event: None,
            pointer_management: PointerData::default(),
            status: StateMachineEngineStatus::Stopped,
            event_queue: EventQueue::new(),
            internal_event_queue: EventQueue::new(),
            current_event: None,
            current_internal_event: None,
            str_interner: DotStringInterner::new(),
            state_history: Vec::new(),
            max_cycle_count: max_cycle_count.unwrap_or(20),
            current_cycle_count: 0,
            action_mutated_inputs: false,
            tween_transition_target_state: None,
            tween_target_frame: None,
            tween_source_exited: false,
            elapsed_time: 0.0,
            elapsed_time_states: FxHashSet::default(),
            elapsed_time_in_global: false,
            rng: oorandom::Rand32::new(DEFAULT_RNG_SEED),
            rng_seed: DEFAULT_RNG_SEED,
        };

        let parsed_state_machine = match parsed_state_machine {
            Ok(parsed) => parsed,
            Err(e) => {
                let message = format!("Parsing error: {e}");

                new_state_machine.observe_on_error(message.as_str());

                return Err(e);
            }
        };

        /* Build all input variables into hashmaps for easier use */
        if let Some(inputs) = &parsed_state_machine.inputs {
            for input in inputs {
                match input {
                    Input::Numeric { name, value } => {
                        new_state_machine.inputs.set_initial_numeric(name, *value);
                    }
                    Input::String { name, value } => {
                        new_state_machine.inputs.set_initial_string(name, value);
                    }
                    Input::Boolean { name, value } => {
                        new_state_machine.inputs.set_initial_boolean(name, *value);
                    }
                    Input::Event { name } => {
                        new_state_machine.inputs.set_initial_event(name);
                    }
                }
            }
        }

        /*
           Set the reference to the global state so that we can easily
           Access it when evaluating transitions
        */
        for state in &parsed_state_machine.states {
            if let State::GlobalState { .. } = state {
                new_state_machine.global_state = Some(state.clone());
            }
        }

        new_state_machine.state_machine = parsed_state_machine;

        // Canonicalize all identifiers so runtime comparisons hit ptr_eq.
        new_state_machine
            .state_machine
            .intern_identifiers(&mut new_state_machine.str_interner);

        let (states, in_global) = compute_elapsed_time_states(&new_state_machine.state_machine);
        new_state_machine.elapsed_time_states = states;
        new_state_machine.elapsed_time_in_global = in_global;

        new_state_machine.init_listened_layers();

        let check_report = Self::security_check_pipeline(&new_state_machine);

        match check_report {
            Ok(_) => {}
            Err(error) => {
                let message = format!("Load: {error}");

                new_state_machine.observe_on_error(message.as_str());

                return Err(error);
            }
        }

        Ok(new_state_machine)
    }

    fn security_check_pipeline(state_machine: &StateMachineEngine) -> Result<(), Error> {
        state_machine_state_check_pipeline(state_machine)
    }

    pub fn start(&mut self, open_url: &OpenUrlPolicy) -> Result<(), crate::player::Error> {
        // Reset to first frame
        let _ = self.player.stop();
        self.player.set_mode(Mode::Forward);
        self.player.set_speed(1.0);
        self.player.set_loop(false);
        self.player.set_loop_count(0);
        self.player.set_autoplay(false);

        // Start can still be called even if load failed. If load failed initial and states will be empty.
        if self.state_machine.initial.is_empty() || self.state_machine.states.is_empty() {
            return Err(crate::player::Error::Unknown);
        }

        self.open_url_requires_user_interaction = open_url.require_user_interaction;

        if !open_url.whitelist.is_empty() {
            let mut whitelist = Whitelist::new();

            for entry in &open_url.whitelist {
                whitelist.add(entry);
            }

            self.open_url_whitelist = whitelist;
        }

        self.elapsed_time = 0.0;
        self.rng = oorandom::Rand32::new(self.rng_seed);

        let initial = &self.state_machine.initial.clone();

        let err = self.set_current_state(initial, None, false);
        match err {
            Ok(_) => {}
            Err(error) => {
                let message = format!("Error setting initial state: {error:?}");

                self.observe_on_error(message.as_str());

                return Err(crate::player::Error::Unknown);
            }
        }

        if self.status == StateMachineEngineStatus::Running {
            return Ok(());
        }

        self.observe_on_start();

        self.status = StateMachineEngineStatus::Running;

        let _ = self.run_current_state_pipeline();

        Ok(())
    }

    pub fn stop(&mut self) {
        self.status = StateMachineEngineStatus::Stopped;
        self.curr_event = None;

        self.observe_on_stop();

        self.player.set_mode(self.cached_mode);
        self.player.set_speed(self.cached_speed);
        self.player.set_loop(self.cached_loop_animation);
        self.player.set_loop_count(self.cached_loop_count);
        self.player
            .set_use_frame_interpolation(self.cached_use_frame_interpolation);
        let _ = self.player.set_background(self.cached_background);
        let _ = self.player.set_segment(self.cached_segment);
        self.player.set_marker(self.cached_marker.as_deref());
        let _ = self.player.set_layout(self.cached_layout);
        self.player.set_autoplay(self.cached_autoplay);
    }

    /// For external use only.
    /// `mut self` here drops state_machine which releases the borrow of `dotlottie_player`
    pub fn release(mut self) {
        if self.status != StateMachineEngineStatus::Stopped {
            self.stop();
        }
    }

    pub fn status(&self) -> &'static str {
        match self.status {
            StateMachineEngineStatus::Running => "Running",
            StateMachineEngineStatus::Tweening => "Tweening",
            StateMachineEngineStatus::Stopped => "Stopped",
        }
    }

    pub fn interactions(&self) -> impl Iterator<Item = &Interaction> {
        self.state_machine.interactions.iter().flatten()
    }

    /// The event types the host framework has to forward to the engine.
    pub fn framework_setup(&self) -> Vec<String> {
        let mut kinds: Vec<EventKind> = Vec::new();

        for interaction in self.interactions() {
            let kind = interaction.kind();
            kinds.push(kind);
            if matches!(kind, EventKind::PointerEnter | EventKind::PointerExit) {
                kinds.push(EventKind::PointerMove);
            }
        }

        kinds.sort_unstable_by_key(|kind| kind.as_str());
        kinds.dedup();
        kinds
            .into_iter()
            .map(|kind| kind.as_str().to_owned())
            .collect()
    }

    /// Positions (within the flattened interaction list) of the interactions
    /// matching `event_type_filter` and `predicate`.
    fn interaction_indices(
        &self,
        event_type_filter: Option<EventKind>,
        predicate: &dyn Fn(&Interaction) -> bool,
    ) -> Vec<usize> {
        self.state_machine
            .interactions
            .iter()
            .flatten()
            .enumerate()
            .filter(|(_, interaction)| {
                event_type_filter.is_none_or(|kind| kind == interaction.kind())
                    && predicate(interaction)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn init_listened_layers(&mut self) {
        self.pointer_management.listened_layers = self
            .interactions()
            .filter_map(|interaction| {
                let layer = interaction.get_layer_name()?;
                let kind = interaction.kind();
                matches!(
                    kind,
                    EventKind::PointerEnter
                        | EventKind::PointerExit
                        | EventKind::PointerUp
                        | EventKind::PointerDown
                )
                .then(|| (layer.clone(), kind))
            })
            .collect();
    }

    fn get_state(&self, state_name: &str) -> Option<State> {
        self.global_state
            .iter()
            .chain(&self.state_machine.states)
            .find(|state| state.name() == state_name)
            .cloned()
    }

    pub fn resume_from_tweening(&mut self) {
        if self.status != StateMachineEngineStatus::Tweening {
            return;
        }

        self.status = StateMachineEngineStatus::Running;

        if let Some(target_state) = &self.tween_transition_target_state {
            self.current_state = Some(target_state.clone());

            self.tween_transition_target_state = None;

            self.observe_on_state_entered(self.current_state_name());

            let state = self.current_state.take();

            if let Some(state) = state {
                let _ = state.enter(self);

                if let Some(target_frame) = self.tween_target_frame.take() {
                    self.player.sync_tween_frame(target_frame);
                }

                self.current_state = Some(state);
            }
        }
    }

    fn abort_tweening(&mut self) {
        if self.status != StateMachineEngineStatus::Tweening {
            return;
        }
        self.status = StateMachineEngineStatus::Running;
        self.tween_transition_target_state = None;
        self.tween_target_frame = None;
    }

    // Set the current state to the target state
    // Manage performing entry and exit actions
    // As well as executing the state's type (Currently on PlaybackState has an effect on playback)
    fn set_current_state(
        &mut self,
        state_name: &str,
        causing_transition: Option<Tween>,
        called_from_global: bool,
    ) -> Result<(), Error> {
        let interrupting_tween = self.status == StateMachineEngineStatus::Tweening;

        // Redirecting to the state already being tweened to is a no-op, but a forced
        // override must still take effect.
        if interrupting_tween && causing_transition.is_some() {
            if let Some(target) = &self.tween_transition_target_state {
                if target.name() == state_name {
                    return Ok(());
                }
            }
        }

        let source_already_exited = interrupting_tween && self.tween_source_exited;

        let new_state = self.get_state(state_name);
        if let Some(new_state) = new_state {
            let entering = new_state.name().clone();
            self.observe_on_transition(self.current_state_name(), entering);
            if self.current_state.is_some() && !source_already_exited {
                let state = self.current_state.take();
                if let Some(state) = state {
                    if !called_from_global {
                        let _ = state.exit(self);
                    }
                    self.current_state = Some(state);
                }
            }
            if !source_already_exited {
                self.observe_on_state_exit(self.current_state_name());
            }
            self.curr_event = None;

            // Since the blended transition will take time
            // We have to save the target state and do the final transition when tweening has completed
            // The state machine is alerted of tweening finishing because the player calls the resume_from_tweening() method
            if let Some(Tween { duration, easing }) =
                causing_transition.filter(|tween| !tween.is_instant())
            {
                let segment_ref = match &new_state {
                    State::PlaybackState { segment, .. } => segment.as_deref(),
                    _ => None,
                };
                let is_reverse = match &new_state {
                    State::PlaybackState { mode, .. } => {
                        matches!(mode, Some(Mode::Reverse | Mode::ReverseBounce))
                    }
                    _ => false,
                };
                match &new_state {
                    State::PlaybackState {
                        animation: target_animation,
                        ..
                    } => {
                        let same_animation = self
                            .current_state
                            .as_ref()
                            .map(|s| s.animation() == target_animation.as_str())
                            .unwrap_or(false);

                        if same_animation {
                            let target_frame = if let Some(target_segment) = segment_ref {
                                let marker_lookup = self
                                    .player
                                    .markers()
                                    .iter()
                                    .find(|m| m.name.to_str() == Ok(target_segment));

                                marker_lookup.map(|m| {
                                    if is_reverse {
                                        m.segment.end.min(self.player.total_frames() - 1.0)
                                    } else {
                                        m.segment.start
                                    }
                                })
                            } else {
                                Some(if is_reverse {
                                    self.player.total_frames() - 1.0
                                } else {
                                    0.0
                                })
                            };

                            if let Some(target_frame) = target_frame {
                                let tween_result =
                                    self.player.tween(target_frame, duration, easing);

                                if tween_result.is_ok() {
                                    self.tween_transition_target_state = Some(new_state.clone());
                                    self.tween_target_frame = Some(target_frame);
                                    self.tween_source_exited =
                                        source_already_exited || !called_from_global;
                                    self.status = StateMachineEngineStatus::Tweening;
                                    return Ok(());
                                }
                            }
                        }
                    }
                    State::GlobalState { .. } => {
                        return Ok(());
                    }
                }
            }

            // An instant (or cross-animation) transition interrupts any live tween.
            if interrupting_tween {
                self.player.cancel_tween();
                self.abort_tweening();
            }

            self.current_state = Some(new_state);

            self.observe_on_state_entered(self.current_state_name());
            let state = self.current_state.take();
            if let Some(state) = state {
                let _ = state.enter(self);
                self.current_state = Some(state);
            } else {
                return Err(Error::SetStateError);
            }
            return Ok(());
        }
        Err(Error::CreationError)
    }

    fn evaluate_transitions(
        &self,
        state_to_evaluate: &State,
        event: Option<&DotString>,
    ) -> Option<TransitionMatch> {
        let transitions = state_to_evaluate.transitions();
        let event_guarded = transitions.iter().filter(|t| t.contains_event_guard());
        let input_guarded = transitions
            .iter()
            .filter(|t| !t.guards().is_empty() && !t.contains_event_guard());
        let guardless = transitions.iter().filter(|t| t.guards().is_empty());

        // Pending events are served before input routing; guardless comes last.
        event_guarded
            .chain(input_guarded)
            .chain(guardless)
            .find(|t| t.guards().iter().all(|g| g.is_satisfied(self, event)))
            .map(TransitionMatch::new)
    }

    fn evaluate_global_state(&mut self) -> bool {
        if let Some(state_to_evaluate) = &self.global_state {
            if let Some(TransitionMatch {
                to_state,
                tween,
                event_guarded,
            }) = self.evaluate_transitions(state_to_evaluate, self.curr_event.as_ref())
            {
                // Prevent re-entering the current state again. While tweening, the state
                // we are settling into is the tween's target, not the source we are leaving.
                let settled_state = match (&self.status, &self.tween_transition_target_state) {
                    (StateMachineEngineStatus::Tweening, Some(target)) => Some(target.name()),
                    _ => self.current_state.as_ref().map(State::name),
                };

                if settled_state == Some(&to_state) {
                    if event_guarded {
                        self.curr_event = None;
                    }
                    return false;
                }

                let success = self.set_current_state(&to_state, Some(tween), true);

                match success {
                    Ok(()) => {
                        return true;
                    }
                    Err(_) => {
                        return false;
                    }
                }
            }
        }
        false
    }

    pub fn run_current_state_pipeline(&mut self) -> Result<(), Error> {
        // Reset cycle count for each pipeline run
        self.current_cycle_count = 0;

        // If the state machine is not running, or there is no current state, return an error
        // Otherwise this will block the pipeline in a loop
        if self.status == StateMachineEngineStatus::Stopped
            || (self.current_state.is_none() && self.global_state.is_none())
        {
            return Err(Error::NotRunningError);
        }

        let mut tick = true;

        let mut ignore_global = false;

        while tick {
            // Safety fallback to prevent infinite loops
            tick = false;
            let mut ignore_child = false;

            // --------------- Start infinite loop detection
            if self.detect_cycle() {
                self.current_cycle_count += 1;

                if self.current_cycle_count >= self.max_cycle_count {
                    self.stop();
                    self.observe_on_error("InfiniteLoop");
                    return Err(Error::InfiniteLoopError);
                }

                // Clear the history to allow for detecting new cycles
                self.state_history.clear();
            }

            if let Some(state) = &self.current_state {
                self.state_history.push(state.name().clone());
            }

            // --------------- End infinite loop detection

            // Check if there is a global state
            // If there is, evaluate the transitions of the global state first
            if !ignore_global {
                // Global state returned true meaning it changed the current state
                if self.evaluate_global_state() {
                    // Check the current state, if its tweening, stop immediately
                    if self.status == StateMachineEngineStatus::Tweening {
                        break;
                    }
                    // Therfor we need to re-evaluate the global state.
                    // When we entered the state from global, it made on_entry changes.
                    if self.action_mutated_inputs {
                        ignore_global = false;
                        ignore_child = true;

                        tick = true;
                        self.action_mutated_inputs = false;
                    }
                    if self.curr_event.is_some() {
                        ignore_global = false;
                        ignore_child = true;

                        tick = true;
                    }
                }
            }

            if !ignore_child {
                if let Some(current_state_to_evaluate) = &self.current_state {
                    if let Some(TransitionMatch {
                        to_state, tween, ..
                    }) = self
                        .evaluate_transitions(current_state_to_evaluate, self.curr_event.as_ref())
                    {
                        let success = self.set_current_state(&to_state, Some(tween), false);

                        match success {
                            Ok(()) => {
                                // Check the current state, if its tweening, stop immediately
                                if self.status == StateMachineEngineStatus::Tweening {
                                    break;
                                }
                                // Re-evaluate global state, a input was changed
                                if self.action_mutated_inputs {
                                    tick = true;

                                    ignore_global = false;
                                    self.action_mutated_inputs = false;
                                }
                                // Re-evaluate global state, an event was fired
                                else if self.curr_event.is_some() {
                                    tick = true;

                                    ignore_global = false;
                                }
                                // Re-evaluate current state, ignore global since no inputs were changed or events fired
                                else {
                                    tick = true;

                                    ignore_global = true;
                                }
                            }
                            Err(_) => {
                                break;
                            }
                        }
                    }
                }
            }
        }

        // An unconsumed event stays pending until the current state exits.
        Ok(())
    }

    fn detect_cycle(&self) -> bool {
        match self.state_history.split_last() {
            Some((last, rest)) => rest.contains(last),
            None => false,
        }
    }

    /// Run the actions of the interactions at `indices`. The list is moved
    /// out while the actions run (they need `&mut self`), then put back.
    fn run_interaction_actions(&mut self, indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        let interactions = self.state_machine.interactions.take();
        if let Some(list) = &interactions {
            for &index in indices {
                for action in list[index].actions() {
                    // Run the pipeline because interactions are outside of the evaluation pipeline loop
                    let _ = action.execute(self, true, false);
                }
            }
        }
        self.state_machine.interactions = interactions;
    }

    fn manage_explicit_events(&mut self, event: &Event, x: f32, y: f32) {
        let mut matched = Vec::new();
        let mut entered_layer = self.pointer_management.curr_entered_layer.clone();

        for (index, interaction) in self.state_machine.interactions.iter().flatten().enumerate() {
            if interaction.kind() != event.kind() {
                continue;
            }

            let Some(layer) = interaction.get_layer_name() else {
                matched.push(index);
                continue;
            };

            if let Event::PointerExit { x, y } = event {
                if self.pointer_management.curr_entered_layer == *layer
                    && !self
                        .player
                        .renderer
                        .hit_test(Point { x: *x, y: *y }, layer)
                        .unwrap_or(false)
                {
                    entered_layer = DotString::empty();
                    matched.push(index);
                }
            } else if self
                .player
                .renderer
                .hit_test(Point { x, y }, layer)
                .unwrap_or(false)
            {
                entered_layer = layer.clone();
                matched.push(index);
            }
        }

        self.pointer_management.curr_entered_layer = entered_layer;
        self.run_interaction_actions(&matched);
    }

    fn manage_cross_platform_events(&mut self, event: &Event, x: f32, y: f32) {
        let mut matched = Vec::new();

        // Manage pointerMove interactions
        if event.kind() == EventKind::PointerMove {
            matched.extend(self.interaction_indices(Some(EventKind::PointerMove), &|_| true));
        }

        // Check if we've moved the pointer over any of the pointerEnter/Exit interactions
        // If we've changed layers, perform exit actions
        // If we don't hit any layers, perform exit actions
        let mut hit = false;
        let old_layer = self.pointer_management.curr_entered_layer.clone();

        // Loop through all layers we're listening to
        for i in 0..self.pointer_management.listened_layers.len() {
            let (layer, listened_for) = &self.pointer_management.listened_layers[i];

            // We're only interested in the listened layers that need enter / exit event
            if (*listened_for != EventKind::PointerEnter && *listened_for != EventKind::PointerExit)
                || !self
                    .player
                    .renderer
                    .hit_test(Point { x, y }, layer)
                    .unwrap_or(false)
            {
                continue;
            }

            hit = true;

            if self.pointer_management.curr_entered_layer == *layer {
                break;
            }

            let entered = layer.clone();
            self.pointer_management.curr_entered_layer = entered.clone();

            matched.extend(
                self.interaction_indices(Some(EventKind::PointerEnter), &|i| {
                    i.get_layer_name() == Some(&entered)
                }),
            );
        }

        // We didn't hit any listened layers
        if !hit && !old_layer.is_empty() {
            self.pointer_management.curr_entered_layer = DotString::empty();

            // Add the actions of every PointerExit interaction that depended on the layer we've just exited
            matched.extend(
                self.interaction_indices(Some(EventKind::PointerExit), &|i| {
                    i.get_layer_name() == Some(&old_layer)
                }),
            );
        }

        self.run_interaction_actions(&matched);
    }

    // How pointer event are managed depending on the interaction's event and the sent event.
    // Since we can't detect PointerMove on mobile, we can still check PointerDown/Up and see if it's entered or exited a layer.
    //
    // | -------------------------------- | ----------------------------- | ----------- |
    // | Interaction Event type              | Web                           | Mobile      |
    // | -------------------------------- | ----------------------------- | ----------- |
    // | PointerDown (No Layer)           | PointerDown                   | PointerDown |
    // | PointerDown (With Layer)         | PointerDown                   | PointerDown |
    // | PointerUp (No Layer)             | PointerUp                     | PointerUp   |
    // | PointerUp (With Layer)           | PointerUp                     | PointerUp   |
    // | PointerMove (No Layer)           | PointerMove                   | PointerDown |
    // | PointerEnter (No Layer)          | PointerEnter                  | Not avail.  |
    // | PointerEnter (With Layer)        | PointerMove + PointerEnter    | PointerDown |
    // | PointerExit (No Layer)           | PointerExit                   | Not avail.  |
    // | PointerExit (With Layer)         | PointerMove + PointerExit     | PointerUp   |
    // | Click (With Layer)               | Click                         | Tap         |
    // | Click (No Layer)                 | Click                         | Tap         |
    // | ---------------------------------|-------------------------------| ----------- |

    // Notes:
    // Atm, PointerEnter/Exit without layers is not supported on mobile.
    // This is because if we allow pointerDown to activate PointerEnter/Exit,
    // It would override PointerDown with layers, which is not a great experience.
    // With the current setup we can have an action that happens when the cursor is over the canvas
    // and another action that happens when the cursor is over a specific layer.
    fn manage_pointer_event(&mut self, event: &Event) {
        let (x, y) = event.position();
        self.pointer_management.pointer_x = x;
        self.pointer_management.pointer_y = y;

        // This will handle PointerDown, PointerUp, PointerEnter, PointerExit, Click
        if !matches!(event, Event::PointerMove { .. }) {
            self.manage_explicit_events(event, x, y);
        }

        // We're left with PointerMove
        // Also perform checks for PointerDown and PointerUp, a mobile framework could of sent them and validate PointerEnter/Exit interactions.
        if matches!(
            event,
            Event::PointerMove { .. } | Event::PointerDown { .. } | Event::PointerUp { .. }
        ) {
            self.manage_cross_platform_events(event, x, y);
        }
    }

    fn manage_player_events(&mut self, event: &Event) {
        let Some(current_state) = self.current_state.as_ref().map(State::name) else {
            return;
        };

        let matched: Vec<usize> = self.interaction_indices(Some(event.kind()), &|interaction| {
            matches!(
                interaction,
                Interaction::OnComplete { state_name, .. }
                    | Interaction::OnLoopComplete { state_name, .. }
                    if state_name == current_state
            )
        });

        self.run_interaction_actions(&matched);
    }

    pub fn post_event(&mut self, event: &Event) {
        self.pointer_management.most_recent_event = Some(event.clone());

        match event.kind() {
            EventKind::OnComplete | EventKind::OnLoopComplete => self.manage_player_events(event),
            _ => self.manage_pointer_event(event),
        }
    }

    /**
     * Force a state change to the target state. Will not input an evaluation
     * after entering the target state.
     *
     * @params state_name: The name of the state to change to.
     * @params do_tick: If true, the state machine will run the transition evaluation pipeline after changing the state.
     */
    pub fn override_current_state(
        &mut self,
        state_name: &str,
        do_tick: bool,
    ) -> Result<(), crate::player::Error> {
        if self.set_current_state(state_name, None, false).is_err() {
            return Err(crate::player::Error::Unknown);
        }

        if do_tick {
            return if self.run_current_state_pipeline().is_ok() {
                Ok(())
            } else {
                Err(crate::player::Error::Unknown)
            };
        }

        Ok(())
    }

    /// Owned name for the FFI boundary. Internally prefer [`Self::current_state_name`].
    pub fn get_current_state_name(&self) -> String {
        self.current_state
            .as_ref()
            .map_or_else(String::new, |state| state.name().as_str().to_owned())
    }

    /// The current state's interned name.
    fn current_state_name(&self) -> DotString {
        self.current_state
            .as_ref()
            .map_or_else(DotString::empty, |state| state.name().clone())
    }

    fn observe_on_state_entered(&mut self, state: DotString) {
        #[cfg(feature = "script")]
        self.player
            .script_hear_machine(crate::script::MachineEvent::StateEntered, state.as_str());
        self.event_queue
            .push(StateMachineEvent::StateEntered { state });
    }

    fn observe_on_state_exit(&mut self, state: DotString) {
        self.event_queue
            .push(StateMachineEvent::StateExit { state });
    }

    fn observe_on_transition(&mut self, previous_state: DotString, new_state: DotString) {
        self.event_queue.push(StateMachineEvent::Transition {
            previous_state,
            new_state,
        });
    }

    pub fn observe_internal_event(&mut self, message: &str) {
        let message = self.str_interner.intern(message);
        self.internal_event_queue
            .push(StateMachineInternalEvent::Message { message });
    }

    pub fn observe_custom_event(&mut self, message: &str) {
        #[cfg(feature = "script")]
        self.player
            .script_hear_machine(crate::script::MachineEvent::Message, message);
        let message = self.str_interner.intern(message);
        self.event_queue
            .push(StateMachineEvent::CustomEvent { message });
    }

    pub fn observe_on_error(&mut self, message: &str) {
        let message = self.str_interner.intern(message);
        self.event_queue.push(StateMachineEvent::Error { message });
    }

    pub fn observe_string_input_value_change(
        &mut self,
        input_name: &str,
        old_value: &str,
        new_value: &str,
    ) {
        if old_value == new_value {
            return;
        }
        let name = self.str_interner.intern(input_name);
        let old_value = self.str_interner.intern(old_value);
        let new_value = self.str_interner.intern(new_value);
        self.event_queue.push(StateMachineEvent::StringInputChange {
            name,
            old_value,
            new_value,
        });
    }

    pub fn observe_numeric_input_value_change(
        &mut self,
        input_name: &str,
        old_value: f32,
        new_value: f32,
    ) {
        if old_value == new_value {
            return;
        }
        let name = self.str_interner.intern(input_name);
        self.event_queue
            .push(StateMachineEvent::NumericInputChange {
                name,
                old_value,
                new_value,
            });
    }

    pub fn observe_boolean_input_value_change(
        &mut self,
        input_name: &str,
        old_value: bool,
        new_value: bool,
    ) {
        if old_value == new_value {
            return;
        }
        let name = self.str_interner.intern(input_name);
        self.event_queue
            .push(StateMachineEvent::BooleanInputChange {
                name,
                old_value,
                new_value,
            });
    }

    pub fn observe_on_start(&mut self) {
        self.event_queue.push(StateMachineEvent::Start);
    }

    pub fn observe_on_stop(&mut self) {
        self.event_queue.push(StateMachineEvent::Stop);
    }

    pub fn observe_on_input_fired(&mut self, input_name: &str) {
        let name = self.str_interner.intern(input_name);
        self.event_queue
            .push(StateMachineEvent::InputFired { name });
    }

    fn check_completion(&mut self) {
        match self.player.pop_completion_event() {
            CompletionEvent::Completed => {
                self.post_event(&Event::OnComplete);
            }
            CompletionEvent::LoopCompleted => {
                self.post_event(&Event::OnLoopComplete);
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, dt: f32) -> Result<bool, crate::player::Error> {
        let ticked = self.player.tick(dt);

        #[cfg(feature = "script")]
        self.obey_script();

        self.check_completion();

        if self.status == StateMachineEngineStatus::Tweening
            && self.player.status() != crate::Status::Tweening
        {
            match self.player.take_tween_outcome() {
                Some(TweenOutcome::Completed) => {
                    self.resume_from_tweening();

                    // Guards satisfied mid-tween were evaluated against the source state.
                    let _ = self.run_current_state_pipeline();
                }
                Some(TweenOutcome::Cancelled) => self.abort_tweening(),
                None => {
                    debug_assert!(false, "tween ended without recording an outcome");
                    self.abort_tweening();
                }
            }
        }

        if self.status != StateMachineEngineStatus::Stopped {
            self.elapsed_time_increment(dt);

            // Re-evaluate the pipeline if either the GlobalState routes by
            // elapsedTime (every tick has to check it) or the current
            // PlaybackState has its own elapsedTime guard.
            if self.status == StateMachineEngineStatus::Running
                || self.status == StateMachineEngineStatus::Tweening
            {
                let needs_eval = self.elapsed_time_in_global
                    || self
                        .current_state
                        .as_ref()
                        .map(|s| self.elapsed_time_states.contains(s.name()))
                        .unwrap_or(false);
                if needs_eval {
                    let _ = self.run_current_state_pipeline();
                }
            }
        }

        ticked
    }

    // Applies what the script asked for during the tick.
    #[cfg(feature = "script")]
    fn obey_script(&mut self) {
        use crate::script::MachineCommand;
        for command in self.player.script_machine_commands() {
            match command {
                MachineCommand::Number(name, value) => {
                    self.set_numeric_input(&name, value, true, false);
                }
                MachineCommand::Boolean(name, value) => {
                    self.set_boolean_input(&name, value, true, false);
                }
                MachineCommand::Text(name, value) => {
                    self.set_string_input(&name, &value, true, false);
                }
                MachineCommand::Fire(name) => {
                    let _ = self.fire(&name, true);
                }
            }
        }
    }

    fn elapsed_time_increment(&mut self, dt: f32) {
        self.elapsed_time += (dt * 0.001).max(0.0);
    }

    pub fn get_inputs(&self) -> Vec<String> {
        let mut result = Vec::with_capacity((self.inputs.len() + 1) * 2);
        result.push(ELAPSED_TIME.to_string());
        result.push("Numeric".to_string());
        for name in self.inputs.numeric.keys() {
            result.push(name.as_str().to_owned());
            result.push("Numeric".to_string());
        }
        for name in self.inputs.boolean.keys() {
            result.push(name.as_str().to_owned());
            result.push("Boolean".to_string());
        }
        for name in self.inputs.string.keys() {
            result.push(name.as_str().to_owned());
            result.push("String".to_string());
        }
        for name in self.inputs.event.iter() {
            result.push(name.as_str().to_owned());
            result.push("Event".to_string());
        }
        result
    }
}

/// Returns:
///   - the set of PlaybackState names whose transitions reference `elapsedTime`
///   - whether the GlobalState's transitions reference `elapsedTime`
///
/// The GlobalState routes regardless of which PlaybackState is current, so the
/// per-tick gate must fire on every tick when it has elapsedTime guards —
/// independent of `current_state`.
fn compute_elapsed_time_states(state_machine: &StateMachine) -> (FxHashSet<DotString>, bool) {
    let mut set = FxHashSet::default();
    let mut in_global = false;
    for state in &state_machine.states {
        if guards_reference_elapsed_time(state.transitions()) {
            match state {
                State::GlobalState { .. } => in_global = true,
                State::PlaybackState { .. } => {
                    set.insert(state.name().clone());
                }
            }
        }
    }
    (set, in_global)
}

fn guards_reference_elapsed_time(transitions: &[Transition]) -> bool {
    for transition in transitions {
        for guard in transition.guards() {
            match guard {
                Guard::Numeric {
                    input_name,
                    compare_to,
                    ..
                } => {
                    if input_name == ELAPSED_TIME {
                        return true;
                    }
                    if let StringNumberBool::String(s) = compare_to {
                        if s == ELAPSED_TIME {
                            return true;
                        }
                    }
                }
                Guard::String { .. } | Guard::Boolean { .. } | Guard::Event { .. } => {}
            }
        }
    }
    false
}
