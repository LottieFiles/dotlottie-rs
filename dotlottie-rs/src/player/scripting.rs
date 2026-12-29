use super::*;
use crate::{
    gpu::Source,
    renderer::{multiply_matrices, Overlay},
    script::{self, Given, InputEvent, InputValue, Inputs, Kept, Log, Script, ScriptError},
    sound::Output,
    ManifestInputValue, ManifestScript,
};

#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
enum From {
    File(String),
    Data(Box<[u8]>, [f32; 2]),
}

pub(super) struct Scripting {
    script: Option<Script>,
    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    from: Option<From>,
    error: Option<ScriptError>,
    log: (Log, CString),
    seed: Option<u32>,
    limit: u32,
    is_of_file: bool,
    autoplays: bool,
    kept_inputs: Kept,
    volume: f32,
    #[cfg(target_arch = "wasm32")]
    gpu: Source,
    #[cfg(target_arch = "wasm32")]
    audio: Option<crate::sound::ScriptAudio>,
}

impl Default for Scripting {
    fn default() -> Self {
        Self {
            script: None,
            #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
            from: None,
            error: None,
            log: Default::default(),
            seed: None,
            limit: script::LIMIT,
            is_of_file: false,
            autoplays: true,
            kept_inputs: Kept::default(),
            volume: 1.0,
            #[cfg(target_arch = "wasm32")]
            gpu: Source::default(),
            #[cfg(target_arch = "wasm32")]
            audio: None,
        }
    }
}

impl Scripting {
    fn output(&self) -> Output {
        #[cfg(target_arch = "wasm32")]
        return Output::on(self.audio.clone(), self.volume);
        #[cfg(not(target_arch = "wasm32"))]
        Output::new(self.volume)
    }

    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    pub(super) fn let_go(&mut self) {
        let Some(script) = self.script.take() else {
            return;
        };
        let Some(inputs) = script.inputs() else {
            return;
        };
        let ids = (0..).map_while(|number| Some((inputs.id(number)?, inputs.value(number)?)));
        for (id, value) in ids.filter(|(_, value)| !matches!(value, InputValue::Trigger(_))) {
            self.kept_inputs.set(id, value);
        }
    }
}

fn inputs_of(script: &ManifestScript) -> Inputs {
    let mut inputs = Inputs::default();
    for input in &script.inputs {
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

    inputs
}

impl Player {
    pub fn load_script(&mut self, id: &CStr) -> std::result::Result<(), ScriptError> {
        self.load_file_script(&id.to_string_lossy())
    }

    fn load_file_script(&mut self, id: &str) -> std::result::Result<(), ScriptError> {
        self.unload_script();
        let started = self.start_file_script(id);
        self.scripting.error = started.as_ref().err().cloned();
        self.scripting.is_of_file = true;
        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        {
            self.scripting.from = Some(From::File(id.to_owned()));
        }

        started
    }

    fn start_file_script(&mut self, id: &str) -> std::result::Result<(), ScriptError> {
        let not_found = || ScriptError::NotFound(id.to_owned());
        let manager = self.dotlottie_manager.as_ref().ok_or_else(not_found)?;
        let mut listed = manager.manifest().scripts.iter().flatten();
        let listed = listed.find(|script| script.id == id);
        let size = listed.and_then(|script| script.size);
        let inputs = listed.map(inputs_of).unwrap_or_default();
        let (width, height) = size.map_or_else(|| self.animation_size(), Into::into);
        let store = manager.assets();
        let wasm = store.script(id).ok_or_else(not_found)?;

        self.start_script(&wasm, width, height, Box::new(inputs))
    }

    pub(super) fn start_initial_script(&mut self) {
        let initial = self
            .manifest()
            .and_then(|manifest| manifest.initial.as_ref());
        let id = initial.and_then(|initial| initial.script.clone());
        if let Some(id) = id.filter(|_| self.scripting.autoplays) {
            let _ = self.load_file_script(&id);
        }
    }

    pub(super) fn load_scripts_alone(&mut self, manager: DotLottieManager) -> Result<()> {
        self.unload_file_script();
        self.dotlottie_manager = Some(manager);
        let emptied = self.load_animation_common(|renderer| renderer.unload());
        self.state = State::Idle;
        if emptied.is_err() {
            self.event_queue.push(PlayerEvent::LoadError);
            return emptied;
        }
        #[cfg(feature = "audio")]
        self.setup_audio();
        self.event_queue.push(PlayerEvent::Load);
        self.start_initial_script();

        Ok(())
    }

    pub(super) fn unload_file_script(&mut self) {
        if self.scripting.is_of_file {
            self.unload_script();
        }
    }

    pub fn set_autoplay_scripts(&mut self, autoplay: bool) {
        self.scripting.autoplays = autoplay;
    }

    pub fn autoplay_scripts(&self) -> bool {
        self.scripting.autoplays
    }

    pub fn load_script_data(
        &mut self,
        wasm: &[u8],
        width: f32,
        height: f32,
    ) -> std::result::Result<(), ScriptError> {
        self.unload_script();
        let started = self.start_script(wasm, width, height, Box::default());
        self.scripting.error = started.as_ref().err().cloned();
        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        {
            self.scripting.from = Some(From::Data(wasm.into(), [width, height]));
        }

        started
    }

    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    pub(super) fn restart_script(&mut self) {
        let from = self.scripting.from.take();
        let started = match &from {
            Some(From::File(id)) => self.start_file_script(id),
            Some(From::Data(wasm, [width, height])) => {
                self.start_script(wasm, *width, *height, Box::default())
            }
            None => Ok(()),
        };
        self.scripting.error = started.err();
        self.scripting.from = from;
    }

    fn gpu(&self) -> Source {
        #[cfg(target_arch = "wasm32")]
        return self.scripting.gpu.clone();
        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        {
            if self.losses.are_too_many() {
                return None;
            }
            unsafe { crate::webgpu::native::share(self.renderer.wg_device()) }
        }
        #[cfg(not(any(feature = "tvg-wg", target_arch = "wasm32")))]
        Source::default()
    }

    fn start_script(
        &mut self,
        wasm: &[u8],
        width: f32,
        height: f32,
        mut inputs: Box<Inputs>,
    ) -> std::result::Result<(), ScriptError> {
        if self.renderer.width() == 0 || self.renderer.height() == 0 {
            return Err(ScriptError::NoTarget);
        }
        if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
            return Err(ScriptError::Unsupported("a stage of no size"));
        }
        self.scripting.kept_inputs.give(&mut inputs);
        let size = [width, height];
        let (matrix, canvas) = self.stage(size);
        let given = Given {
            assets: self.assets(),
            output: self.scripting.output(),
            inputs,
            log: self.scripting.log.0.clone(),
            seed: self.scripting.seed.unwrap_or_else(script::random),
            limit: self.scripting.limit,
            gpu: self.gpu(),
        };
        let mut script = Script::load_on(wasm, size, given, &matrix, canvas)?;
        let overlay = script.scene(|scene| Overlay(scene.paint().cast()));
        unsafe { self.renderer.set_overlay(Some(overlay)) }.map_err(|_| ScriptError::NoTarget)?;
        self.scripting.script = Some(script);
        self.scripting.kept_inputs = Kept::default();

        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn set_script_audio(&mut self, page: Option<crate::sound::ScriptAudio>) {
        self.scripting.audio = page;
    }

    #[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
    pub fn set_script_gpu(&mut self, device: Option<web_sys::GpuDevice>) {
        self.scripting.gpu = device;
    }

    #[cfg(feature = "audio")]
    pub(super) fn set_script_volume(&mut self, volume: f32) {
        self.scripting.volume = if volume > 0.0 { volume.min(1.0) } else { 0.0 };
        if let Some(script) = &mut self.scripting.script {
            script.sounds(|sounds| sounds.output().set_volume(self.scripting.volume));
        }
    }

    pub fn unload_script(&mut self) {
        self.scripting.error = None;
        self.scripting.is_of_file = false;
        #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
        {
            self.scripting.from = None;
            self.losses.count = 0;
        }
        self.drop_script();
    }

    pub fn is_script_running(&self) -> bool {
        self.scripting.script.is_some()
    }

    pub fn script_error(&self) -> Option<&ScriptError> {
        self.scripting.error.as_ref()
    }

    pub fn poll_script_log(&mut self) -> Option<&CStr> {
        let (log, line) = &mut self.scripting.log;
        *line = log.take()?;

        Some(line)
    }

    pub fn set_script_seed(&mut self, seed: u32) {
        self.scripting.seed = Some(seed);
    }

    pub fn set_script_limit(&mut self, units: u32) {
        self.scripting.limit = units;
        if let Some(script) = &mut self.scripting.script {
            script.set_limit(units);
        }
    }

    pub fn script_limit(&self) -> u32 {
        self.scripting.limit
    }

    fn drop_script(&mut self) {
        if self.scripting.script.is_some() {
            let _ = unsafe { self.renderer.set_overlay(None) };
            self.scripting.script = None;
        }
    }

    pub fn script_device_event(&mut self, event: &InputEvent) -> Result<()> {
        if !event.is_valid() {
            return Err(Error::InvalidParameter);
        }
        if let Some(script) = &mut self.scripting.script {
            script.push(event);
        }

        Ok(())
    }

    pub fn set_script_input(&mut self, id: &CStr, value: InputValue<'_>) -> Result<()> {
        if self.scripting.script.is_some() {
            let index = self.script_input_index(id);
            return self.set_script_input_at(index.ok_or(Error::InvalidParameter)?, value);
        }
        if !value.is_valid() {
            return Err(Error::InvalidParameter);
        }
        self.scripting.kept_inputs.set(id, value);

        Ok(())
    }

    pub fn script_input_index(&self, id: &CStr) -> Option<u32> {
        self.scripting.script.as_ref()?.inputs()?.number(id)
    }

    pub fn set_script_input_at(&mut self, index: u32, value: InputValue<'_>) -> Result<()> {
        let inputs = self.scripting.script.as_mut().and_then(Script::inputs_mut);
        let inputs = inputs.ok_or(Error::InvalidParameter)?;
        if !value.is_valid() || inputs.is_readonly(index) {
            return Err(Error::InvalidParameter);
        }

        inputs
            .set(index, value)
            .map_err(|_| Error::InvalidParameter)
    }

    pub fn script_input(&self, id: &CStr) -> Option<InputValue<'_>> {
        self.script_input_at(self.script_input_index(id)?)
    }

    pub fn script_input_at(&self, index: u32) -> Option<InputValue<'_>> {
        self.scripting.script.as_ref()?.inputs()?.value(index)
    }

    pub fn poll_script_input(&mut self) -> Option<(&CStr, InputValue<'_>)> {
        let inputs = self.scripting.script.as_mut()?.inputs_mut()?;
        let (index, times) = inputs.poll()?;
        let value = match inputs.value(index)? {
            InputValue::Trigger(_) => InputValue::Trigger(times),
            value => value,
        };

        Some((inputs.id(index)?, value))
    }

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

    pub(super) fn fit_script(&mut self) {
        let Some(size) = self.scripting.script.as_ref().map(Script::size) else {
            return;
        };
        let (matrix, canvas) = self.stage(size);
        if self
            .scripting
            .script
            .as_mut()
            .is_some_and(|script| script.fit(&matrix, canvas))
        {
            self.renderer.invalidate();
        }
    }

    pub(super) fn run_script(&mut self, dt: f32) {
        let Some(size) = self.scripting.script.as_ref().map(Script::size) else {
            return;
        };
        let (matrix, canvas) = self.stage(size);
        let Some(script) = &mut self.scripting.script else {
            return;
        };
        let ran = script
            .tell(&matrix, canvas)
            .and_then(|()| script.update(dt / 1000.0))
            .map(|is_changed| script.fit(&matrix, canvas) || is_changed);
        match ran {
            Ok(true) => self.renderer.invalidate(),
            Ok(false) => {}
            Err(error) => {
                self.scripting.error = Some(error);
                self.drop_script();
            }
        }
    }
}
