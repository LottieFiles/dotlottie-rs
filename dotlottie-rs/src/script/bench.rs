//! What the benches and tests measure apart: a script without the drawing, and
//! ThorVG without a script.

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
pub use crate::sound::Mixing;
use std::rc::Rc;

use super::contract::{Param, FAR, FUNCTIONS};
use super::{link, InputEvent, InputValue, Script, ScriptError};
use crate::assets::Assets;
use crate::renderer::tvg::*;

/// ThorVG, for the effects that are drawn without a script.
#[doc(hidden)]
pub mod tvg {
    pub use crate::renderer::tvg::*;
}

/// What came from a script, however fast the machine is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Counts {
    /// How often the player did what was on the tape.
    pub tapes: u32,
    pub bytes: u32,
    /// Of every byte, in order (FNV-1a), but for places in the script's memory, which
    /// are others in every build of it.
    pub hash: u32,
    /// Whether `hash` is kept: it costs more than the tape does.
    is_hashed: bool,
}

impl Default for Counts {
    fn default() -> Self {
        Self {
            tapes: 0,
            bytes: 0,
            hash: 0x811c_9dc5,
            is_hashed: false,
        }
    }
}

impl Counts {
    pub(crate) fn add(&mut self, tape: &[u8]) {
        self.tapes += 1;
        self.bytes = self.bytes.wrapping_add(tape.len() as u32);
        if self.is_hashed {
            let (words, _) = tape.as_chunks::<4>();
            let places = places(words);
            for (nth, word) in words.iter().enumerate() {
                let is_place = places.contains(&Some(nth));
                for byte in if is_place { [0; 4] } else { *word } {
                    self.hash = (self.hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
                }
            }
        }
    }
}

/// Which words of a tape are places in the script's memory. Only a call that is to be
/// done at once has any, and that is the last.
fn places(tape: &[[u8; 4]]) -> [Option<usize>; 8] {
    let mut places = [None; 8];
    for (index, function) in FUNCTIONS.iter().enumerate() {
        let len: usize = function.params.iter().map(|param| param.flat().len()).sum();
        let Some(call) = tape.len().checked_sub(len + 1) else {
            continue;
        };
        if tape[call] != (index as u32 | FAR).to_le_bytes() {
            continue;
        }
        let mut nth = call + 1;
        for (place, param) in places.iter_mut().zip(function.params) {
            *place = (!matches!(param, Param::I32 | Param::F32)).then_some(nth);
            nth += param.flat().len();
        }
    }

    places
}

/// What the scenes of the guests load: small, so that what is measured is the player.
fn asset(name: &str) -> Option<Vec<u8>> {
    let bytes: &[u8] = match name {
        "picture" => include_bytes!("../../assets/images/red_and_blue.png"),
        "other" => include_bytes!("../../assets/images/red.png"),
        "animation" => include_bytes!("../../assets/animations/lottie/walk.json"),
        _ => return None,
    };
    Some(bytes.to_vec())
}

const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// A script and its scene, on no canvas.
pub struct Bridge {
    script: Script,
    /// How often the pointer was moved.
    moves: u32,
    /// What the lists of its inputs were last set to.
    lists: Vec<f32>,
}

impl Bridge {
    /// ThorVG must be initialized, as it is while there is a `Player`.
    pub fn load(wasm: &[u8], width: f32, height: f32) -> Result<Self, ScriptError> {
        let assets = Assets {
            user: Some(Rc::new(asset)),
            ..Assets::default()
        };
        let script = Script::load(wasm, [width, height], assets)?;

        Ok(Self {
            script,
            moves: 0,
            lists: Vec::new(),
        })
    }

    /// With [`Self::NUMBERS`] inputs that are numbers, by the name `n0` and on, and then
    /// [`Self::LISTS`] that are lists, by `l0`.
    pub fn load_with_inputs(wasm: &[u8], width: f32, height: f32) -> Result<Self, ScriptError> {
        let mut inputs = Box::<super::Inputs>::default();
        for nth in 0..Self::NUMBERS + Self::LISTS {
            let (id, value) = match nth.checked_sub(Self::NUMBERS) {
                None => (format!("n{nth}"), InputValue::Number(0.0)),
                Some(nth) => (format!("l{nth}"), InputValue::Numbers(&[])),
            };
            let id = std::ffi::CString::new(id).unwrap_or_default();
            assert!(inputs.add(&id, value, false), "{id:?} is one too many");
        }
        let given = super::Given {
            inputs,
            ..super::Given::new(Assets::default())
        };
        let size = [width, height];
        let script = Script::load_on(wasm, size, given, &PLAIN, size)?;

        Ok(Self {
            script,
            moves: 0,
            lists: Vec::new(),
        })
    }

    pub const NUMBERS: u32 = 200;
    pub const LISTS: u32 = 10;

    /// Sets the first `count` numbers as an app does, each to another than it was.
    pub fn set_numbers(&mut self, count: u32) {
        self.moves = self.moves.wrapping_add(1);
        let to = (self.moves % 500) as f32;
        for nth in 0..count {
            self.set(nth, InputValue::Number(to + nth as f32));
        }
    }

    /// Sets all lists, which have `count` numbers together, and of each another first one.
    pub fn set_lists(&mut self, count: u32) {
        self.moves = self.moves.wrapping_add(1);
        let len = (count / Self::LISTS) as usize;
        let mut lists = std::mem::take(&mut self.lists);
        if lists.len() != len {
            lists = (0..len).map(|nth| (nth as f32 * 0.1).sin()).collect();
        }
        lists[0] = (self.moves % 100) as f32 * 0.01;
        for nth in 0..Self::LISTS {
            self.set(Self::NUMBERS + nth, InputValue::Numbers(&lists));
        }
        self.lists = lists;
    }

    fn set(&mut self, nth: u32, value: InputValue<'_>) {
        let set = self
            .script
            .inputs_mut()
            .map(|inputs| inputs.set(nth, value));
        debug_assert!(matches!(set, Some(Ok(()))));
    }

    /// Hears of all that the script set, and answers how many that were.
    pub fn poll(&mut self) -> u32 {
        let inputs = self.script.inputs_mut();
        inputs.map_or(0, |inputs| {
            std::iter::from_fn(|| inputs.poll()).count() as u32
        })
    }

    /// Runs a frame and applies it to the scene. Whether it changed any of it.
    pub fn update(&mut self, delta: f32) -> Result<bool, ScriptError> {
        self.script.tell(&PLAIN, self.script.size())?;
        self.script.update(delta)
    }

    /// Hands it as many moves of the pointer, each to another place than the last.
    pub fn move_pointer(&mut self, times: u32) {
        for _ in 0..times {
            self.moves = self.moves.wrapping_add(1);
            self.script.push(&InputEvent {
                kind: InputEvent::POINTER_MOVE,
                x: (self.moves % 1_000) as f32,
                y: 8.0,
                dx: 1.0,
                ..InputEvent::default()
            });
        }
    }

    /// Hands it an event, for its next frame.
    pub fn push(&mut self, event: &InputEvent) {
        self.script.push(event);
    }

    /// Seconds that the player took to do what the script asked for, since this was last asked.
    pub fn take_took(&mut self) -> f64 {
        self.script.vm.host(|host| std::mem::take(&mut host.took))
    }

    /// What came from the script since this was last asked.
    pub fn take_counts(&mut self) -> Counts {
        self.script.take_counts()
    }

    /// Runs `frames` frames, and answers the hash of all that was asked in them.
    pub fn hash(&mut self, frames: u32, delta: f32) -> Result<u32, ScriptError> {
        self.script.vm.host(|host| {
            host.counts = Counts {
                is_hashed: true,
                ..Counts::default()
            };
        });
        for _ in 0..frames {
            self.update(delta)?;
        }

        Ok(self.take_counts().hash)
    }
}

/// How often the engine allocated since this was last asked, where it does not
/// go by Rust's allocator to do so.
#[cfg(script_wamr)]
pub fn engine_allocations() -> u32 {
    super::runtime::counts::allocations()
}

/// Whether the engine here compiled a script, and did not fall back to interpreting it.
#[cfg(script_walrus)]
pub fn is_compiled(wasm: &[u8]) -> Result<bool, ScriptError> {
    let script = Script::load(wasm, [1.0, 1.0], Assets::default())?;

    Ok(script.vm.is_compiled())
}

/// The module as it is given to the engine.
pub fn linked(wasm: &[u8]) -> Result<Vec<u8>, ScriptError> {
    super::check::check(wasm)?;
    link::link(wasm)
}

fn matrix(x: f32, y: f32) -> Tvg_Matrix {
    Tvg_Matrix {
        e11: 1.0,
        e12: 0.0,
        e13: x,
        e21: 0.0,
        e22: 1.0,
        e23: y,
        e31: 0.0,
        e32: 0.0,
        e33: 1.0,
    }
}

/// The scene the guests start from, straight on ThorVG.
pub struct Native {
    canvas: Tvg_Canvas,
    nodes: Vec<Tvg_Paint>,
    time: f32,
    _pixels: Vec<u32>,
}

impl Native {
    /// ThorVG must be initialized, as it is while there is a `Player`.
    pub fn new(count: usize, side: u32) -> Self {
        let mut pixels = vec![0_u32; (side * side) as usize];
        // SAFETY: a player is alive, so ThorVG is initialized, and the pixels
        // live as long as the canvas.
        unsafe {
            let canvas = tvg_swcanvas_create(Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
            tvg_swcanvas_set_target(
                canvas,
                pixels.as_mut_ptr(),
                side,
                side,
                side,
                // As the player of that target has it.
                if cfg!(target_arch = "wasm32") {
                    Tvg_Colorspace_TVG_COLORSPACE_ABGR8888S
                } else {
                    Tvg_Colorspace_TVG_COLORSPACE_ABGR8888
                },
            );
            let root = tvg_scene_new();
            let nodes = (0..count)
                .map(|nth| {
                    let shape = tvg_shape_new();
                    tvg_shape_append_rect(shape, 0.0, 0.0, 6.0, 6.0, 0.0, 0.0, true);
                    let color = 0x3366_CCFF ^ (nth as u32).wrapping_mul(0x9E37_7900);
                    let [r, g, b, a] = color.to_be_bytes();
                    tvg_shape_set_fill_color(shape, r, g, b, a);
                    tvg_scene_add(root, shape);
                    shape
                })
                .collect();
            tvg_canvas_add(canvas, root);
            Self {
                canvas,
                nodes,
                time: 0.0,
                _pixels: pixels,
            }
        }
    }

    /// Moves every node.
    pub fn shift(&mut self) {
        self.time += 0.01;
        for (nth, node) in self.nodes.iter().enumerate() {
            let x = (nth % 100) as f32 * 8.0 + self.time;
            let y = (nth / 100) as f32 * 8.0 + self.time;
            // SAFETY: the node is in the canvas.
            unsafe { crate::scene::set_transform(*node, matrix(x, y)) };
        }
    }

    pub fn draw(&mut self) {
        // SAFETY: the canvas is alive.
        unsafe {
            tvg_canvas_update(self.canvas);
            tvg_canvas_draw(self.canvas, true);
            tvg_canvas_sync(self.canvas);
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: it is not used again.
        unsafe { tvg_canvas_destroy(self.canvas) };
    }
}

/// The same for a page: `times` frames a call, as a browser's clock is coarse.
#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    use super::{Bridge, Counts, InputEvent, Native};

    /// [`crate::set_script_limit`].
    #[wasm_bindgen]
    pub fn limit_scripts(is_on: bool) {
        crate::set_script_limit(is_on);
    }

    #[wasm_bindgen]
    pub struct ScriptBridge(Bridge);

    #[wasm_bindgen]
    impl ScriptBridge {
        #[wasm_bindgen(constructor)]
        pub fn new(wasm: &[u8], width: f32, height: f32) -> Result<Self, JsError> {
            Ok(Self(Bridge::load(wasm, width, height)?))
        }

        pub fn run(&mut self, times: u32) -> Result<(), JsError> {
            for _ in 0..times {
                self.0.update(0.01)?;
            }
            Ok(())
        }

        pub fn with_inputs(wasm: &[u8], width: f32, height: f32) -> Result<Self, JsError> {
            Ok(Self(Bridge::load_with_inputs(wasm, width, height)?))
        }

        /// With as many inputs set before each: numbers, and points of its lists.
        pub fn run_with_inputs(
            &mut self,
            times: u32,
            numbers: u32,
            points: u32,
        ) -> Result<u32, JsError> {
            let mut heard = 0;
            for _ in 0..times {
                self.0.set_numbers(numbers);
                if points > 0 {
                    self.0.set_lists(points);
                }
                self.0.update(0.01)?;
                heard += self.0.poll();
            }
            Ok(heard)
        }

        /// With as many events in each.
        pub fn run_with(&mut self, times: u32, events: u32) -> Result<(), JsError> {
            for _ in 0..times {
                self.0.move_pointer(events);
                self.0.update(0.01)?;
            }
            Ok(())
        }

        /// Presses a key, for the next frame.
        pub fn press(&mut self, code: u32) {
            self.0.push(&InputEvent {
                kind: 7,
                code,
                ..InputEvent::default()
            });
        }

        /// One frame.
        pub fn frame(&mut self, delta: f32) -> Result<(), JsError> {
            self.0.update(delta)?;
            Ok(())
        }

        pub fn hash(&mut self, frames: u32, delta: f32) -> Result<u32, JsError> {
            Ok(self.0.hash(frames, delta)?)
        }

        /// Tapes and bytes since this was last asked.
        pub fn take_counts(&mut self) -> Vec<u32> {
            let Counts { tapes, bytes, .. } = self.0.take_counts();
            vec![tapes, bytes]
        }
    }

    #[wasm_bindgen]
    pub struct NativeScene(Native);

    #[wasm_bindgen]
    impl NativeScene {
        #[wasm_bindgen(constructor)]
        pub fn new(count: usize, side: u32) -> Self {
            Self(Native::new(count, side))
        }

        pub fn run(&mut self, times: u32, is_drawn: bool) {
            for _ in 0..times {
                self.0.shift();
                if is_drawn {
                    self.0.draw();
                }
            }
        }
    }
}
