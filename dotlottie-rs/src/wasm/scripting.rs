use std::ffi::CString;

use wasm_bindgen::prelude::*;

use super::wasm_bindgen_api::DotLottiePlayerWasm;
use crate::{script::sound::ScriptAudio, InputEvent, InputValue, ScriptError};

#[wasm_bindgen(typescript_custom_section)]
const SCRIPT_INPUT: &str = "export type ScriptInput = number | boolean | string | Float32Array;";

#[wasm_bindgen(typescript_custom_section)]
const SCRIPT_ERROR_CODE: &str = "export type ScriptErrorCode = 'InvalidScript' | 'SimdUnsupported' | 'ScriptNotFound' | 'ScriptTimeout' | 'InsufficientCondition';";

fn script_input_to_js(value: InputValue<'_>) -> JsValue {
    match value {
        InputValue::Number(number) => number.into(),
        InputValue::Boolean(is) => is.into(),
        InputValue::Color(bits) | InputValue::Choice(bits) | InputValue::Trigger(bits) => {
            bits.into()
        }
        InputValue::Text(text) => text.into(),
        InputValue::Numbers(numbers) => js_sys::Float32Array::from(numbers).into(),
    }
}

#[wasm_bindgen]
pub fn set_script_threads(count: u32) {
    crate::set_script_threads(count);
}

#[wasm_bindgen]
pub fn set_script_threads_url(url: &str) {
    crate::script::set_threads_url(url);
}

#[wasm_bindgen]
impl DotLottiePlayerWasm {
    pub fn load_script(&mut self, id: &str) -> Result<(), JsError> {
        Ok(self.player.load_script(&CString::new(id)?)?)
    }

    pub fn load_script_data(
        &mut self,
        data: &[u8],
        width: f32,
        height: f32,
    ) -> Result<(), JsError> {
        Ok(self.player.load_script_data(data, width, height)?)
    }

    pub fn set_script_audio(&mut self, audio: Option<ScriptAudio>) {
        self.player.set_script_audio(audio);
    }

    pub fn set_autoplay_scripts(&mut self, v: bool) {
        self.player.set_autoplay_scripts(v);
    }

    pub fn autoplay_scripts(&self) -> bool {
        self.player.autoplay_scripts()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn script_device_event(
        &mut self,
        kind: u8,
        modifiers: u8,
        pointer: u16,
        code: u32,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        pressure: f32,
        age: f32,
    ) -> bool {
        let event = InputEvent {
            kind,
            modifiers,
            pointer,
            code,
            x,
            y,
            dx,
            dy,
            pressure,
            age,
        };

        self.player.script_device_event(&event).is_ok()
    }

    pub fn set_script_number(&mut self, id: &str, value: f32) -> bool {
        self.set_script_input(id, InputValue::Number(value))
    }

    pub fn set_script_boolean(&mut self, id: &str, value: bool) -> bool {
        self.set_script_input(id, InputValue::Boolean(value))
    }

    pub fn set_script_color(&mut self, id: &str, value: u32) -> bool {
        self.set_script_input(id, InputValue::Color(value))
    }

    pub fn set_script_choice(&mut self, id: &str, value: u32) -> bool {
        self.set_script_input(id, InputValue::Choice(value))
    }

    pub fn set_script_text(&mut self, id: &str, value: &str) -> bool {
        self.set_script_input(id, InputValue::Text(value))
    }

    pub fn set_script_numbers(&mut self, id: &str, value: &[f32]) -> bool {
        self.set_script_input(id, InputValue::Numbers(value))
    }

    pub fn fire_script_trigger(&mut self, id: &str) -> bool {
        self.set_script_input(id, InputValue::Trigger(1))
    }

    pub fn script_input_index(&self, id: &str) -> Option<u32> {
        self.player.script_input_index(&CString::new(id).ok()?)
    }

    pub fn set_script_number_at(&mut self, index: u32, value: f32) -> bool {
        let value = InputValue::Number(value);
        self.player.set_script_input_at(index, value).is_ok()
    }

    #[wasm_bindgen(unchecked_return_type = "ScriptInput | undefined")]
    pub fn script_input(&self, id: &str) -> JsValue {
        let value = CString::new(id).ok();
        let value = value.and_then(|id| self.player.script_input(&id));

        value.map_or(JsValue::UNDEFINED, script_input_to_js)
    }

    #[wasm_bindgen(unchecked_return_type = "{ id: string; value: ScriptInput } | null")]
    pub fn poll_script_input(&mut self) -> JsValue {
        let Some((id, value)) = self.player.poll_script_input() else {
            return JsValue::NULL;
        };
        let answer = js_sys::Object::new();
        let id = JsValue::from(&*id.to_string_lossy());
        let _ = js_sys::Reflect::set(&answer, &"id".into(), &id);
        let _ = js_sys::Reflect::set(&answer, &"value".into(), &script_input_to_js(value));

        answer.into()
    }

    pub fn unload_script(&mut self) {
        self.player.unload_script();
    }

    pub fn is_script_running(&self) -> bool {
        self.player.is_script_running()
    }

    pub fn script_error(&self) -> Option<String> {
        self.player.script_error().map(ToString::to_string)
    }

    #[wasm_bindgen(unchecked_return_type = "ScriptErrorCode | undefined")]
    pub fn script_error_code(&self) -> Option<String> {
        let code = match self.player.script_error()? {
            ScriptError::OutOfFuel => "ScriptTimeout",
            ScriptError::NotFound(_) => "ScriptNotFound",
            ScriptError::SimdUnsupported => "SimdUnsupported",
            ScriptError::NoTarget => "InsufficientCondition",
            _ => "InvalidScript",
        };

        Some(code.to_owned())
    }

    pub fn set_script_limit(&mut self, units: u32) {
        self.player.set_script_limit(units);
    }

    pub fn script_limit(&self) -> u32 {
        self.player.script_limit()
    }

    pub fn poll_script_log(&mut self) -> Option<String> {
        let line = self.player.poll_script_log()?;

        Some(line.to_string_lossy().into_owned())
    }

    pub fn set_script_seed(&mut self, seed: u32) {
        self.player.set_script_seed(seed);
    }
}

impl DotLottiePlayerWasm {
    fn set_script_input(&mut self, id: &str, value: InputValue<'_>) -> bool {
        CString::new(id).is_ok_and(|id| self.player.set_script_input(&id, value).is_ok())
    }
}
