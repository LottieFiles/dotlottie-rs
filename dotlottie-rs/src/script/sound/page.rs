use wasm_bindgen::prelude::*;

use super::{file::Info, Record};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
export interface ScriptAudio {
  addFile(sound: number, data: Uint8Array): void;
  addSamples(sound: number, samples: Float32Array, rate: number, stereo: boolean): void;
  remove(sound: number): void;
  play(records: Uint32Array): boolean;
  setVolume(volume: number): void;
  end(): void;
}
"#;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "ScriptAudio")]
    #[derive(Clone)]
    pub type ScriptAudio;

    #[wasm_bindgen(method, catch, js_name = addFile)]
    fn add_file(this: &ScriptAudio, sound: u32, data: Vec<u8>) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch, js_name = addSamples)]
    fn add_samples(
        this: &ScriptAudio,
        sound: u32,
        samples: &[f32],
        rate: u32,
        is_stereo: bool,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn remove(this: &ScriptAudio, sound: u32) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn play(this: &ScriptAudio, records: &[u32]) -> Result<bool, JsValue>;

    #[wasm_bindgen(method, catch, js_name = setVolume)]
    fn set_volume(this: &ScriptAudio, volume: f32) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    fn end(this: &ScriptAudio) -> Result<(), JsValue>;
}

pub(crate) struct Output {
    page: Option<ScriptAudio>,
    volume: f32,
    is_open: bool,
    freed: usize,
}

impl Output {
    pub(crate) const fn on(page: Option<ScriptAudio>, volume: f32) -> Self {
        Self {
            page,
            volume,
            is_open: false,
            freed: 0,
        }
    }

    fn open(&mut self) -> Option<&ScriptAudio> {
        let page = self.page.as_ref()?;
        if !self.is_open {
            self.is_open = true;
            let _ = page.set_volume(self.volume);
        }

        Some(page)
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if let Some(page) = self.page.as_ref().filter(|_| self.is_open) {
            let _ = page.set_volume(volume);
        }
    }

    pub(crate) fn add_file(&mut self, sound: u32, data: Vec<u8>, info: Info) {
        if let Some(page) = self.open() {
            let _ = page.add_file(sound, info.alone(data));
        }
    }

    pub(crate) fn add_samples(&mut self, sound: u32, samples: &[f32], rate: u32, is_stereo: bool) {
        if let Some(page) = self.open() {
            let _ = page.add_samples(sound, samples, rate, is_stereo);
        }
    }

    pub(crate) fn remove(&mut self, sound: u32, samples: usize) {
        self.freed += samples;
        if let Some(page) = &self.page {
            let _ = page.remove(sound);
        }
    }

    pub(crate) fn freed(&mut self) -> usize {
        std::mem::take(&mut self.freed)
    }

    pub(crate) fn play(&mut self, records: &[Record]) -> bool {
        let words = unsafe {
            std::slice::from_raw_parts(records.as_ptr().cast(), records.len() * Record::WORDS)
        };
        self.page
            .as_ref()
            .is_some_and(|page| page.play(words).unwrap_or(false))
    }

    pub(crate) const fn has_room(&self) -> bool {
        true
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(page) = self.page.as_ref().filter(|_| self.is_open) {
            let _ = page.end();
        }
    }
}
