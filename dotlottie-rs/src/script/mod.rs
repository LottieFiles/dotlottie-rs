//! Runs a script: a WebAssembly module built against `wit/script.wit`, which
//! composes a scene that is drawn over the animation.

#[cfg(feature = "script-bench")]
pub mod bench;
mod check;
mod contract;
mod device;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod device_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod draw_tests;
#[cfg(all(test, feature = "dotlottie", not(target_arch = "wasm32")))]
mod file_tests;
mod host;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod job_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod kind_tests;
mod link;
mod mailbox;
mod runtime;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

use crate::assets::Assets;
use crate::scene::Scene;
use crate::sound::{Output, Sounds};
use device::Device;
pub use device::InputEvent;
use host::Host;
use runtime::Vm;

/// What a script may spend as it starts: about as many instructions.
const START_FUEL: i32 = 1 << 30;
/// And in a frame, which is some 40 ms where it is compiled.
const FRAME_FUEL: i32 = 1 << 27;

/// Why a script was not loaded, or was stopped.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ScriptError {
    #[error("not a WebAssembly module: {0}")]
    Malformed(&'static str),
    #[error("the script has {0}")]
    Unsupported(&'static str),
    /// The engine here has no SIMD. Load the script's build without it.
    #[error("the script needs SIMD, which this player does not have")]
    SimdUnsupported,
    #[error("the script imports `{0}`, which this player does not have")]
    UnknownImport(String),
    #[error("the script does not export `{0}`")]
    MissingExport(&'static str),
    #[error("the script did not compile: {0}")]
    Compile(String),
    #[error("the file has no script `{0}`")]
    NotFound(String),
    #[error("no render target is set")]
    NoTarget,
    #[error("the script ran for too long")]
    OutOfFuel,
    #[error("the script passed {0}")]
    Refused(&'static str),
    #[error("the script failed: {0}")]
    Trap(String),
}

/// A script that was loaded, and its scene.
pub(crate) struct Script {
    vm: Vm,
    /// What it is told next, if it asks for the device.
    device: Option<Device>,
    size: [f32; 2],
    /// How its scene was last fitted to the canvas.
    fitted: [f32; 9],
}

impl Script {
    /// [`Self::load_on`] a canvas that shows just the stage.
    #[cfg(any(test, feature = "script-bench"))]
    pub(crate) fn load(wasm: &[u8], size: [f32; 2], assets: Assets) -> Result<Self, ScriptError> {
        const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        Self::load_on(wasm, size, assets, Output::new(0.0), &PLAIN, size)
    }

    /// Checks, links and starts `wasm`, whose stage is `size` and is on the canvas as
    /// `matrix` says. Its pictures, fonts, animations and sounds are of `assets`, and
    /// `output` plays the last.
    pub(crate) fn load_on(
        wasm: &[u8],
        size: [f32; 2],
        assets: Assets,
        output: Output,
        matrix: &[f32; 9],
        canvas: [f32; 2],
    ) -> Result<Self, ScriptError> {
        check::check(wasm)?;
        let linked = link::link_for(wasm, runtime::sharing())?;
        let sounds = Sounds::new(assets.clone(), output);
        let scene = Scene::new(assets).map_err(ScriptError::Refused)?;
        let mut script = Self {
            vm: Vm::new(&linked, Host::new(scene, sounds))?,
            device: linked.has_device.then(Device::new),
            size,
            fitted: [0.0; 9],
        };
        // Gives it its first ids.
        script.vm.drain()?;
        script.tell(matrix, canvas)?;

        // What the script's language runs of itself comes before its `init`.
        for name in [link::START, link::INITIALIZE] {
            script.vm.run(name, &[], START_FUEL)?;
        }
        script.vm.run(link::INIT, &size, START_FUEL)?;
        // It may be drawn before its first `update`.
        script.flush()?;

        Ok(script)
    }

    /// Keeps an event that is valid for the next [`Self::tell`].
    pub(crate) fn push(&mut self, event: &InputEvent) {
        if let Some(device) = &mut self.device {
            device.push(event);
        }
    }

    /// Tells the script of the events since this was last called, and what of its stage
    /// a canvas of that size shows, on which it is as `matrix` says.
    pub(crate) fn tell(&mut self, matrix: &[f32; 9], canvas: [f32; 2]) -> Result<(), ScriptError> {
        let Self { vm, device, .. } = self;
        let told = device
            .as_mut()
            .and_then(|device| device.tell(matrix, canvas, |words| vm.tell(words)));

        told.unwrap_or(Ok(()))
    }

    pub(crate) fn size(&self) -> [f32; 2] {
        self.size
    }

    /// Runs a frame of the script, `delta` seconds after the last. Whether
    /// there is anything to draw anew.
    pub(crate) fn update(&mut self, delta: f32) -> Result<bool, ScriptError> {
        self.vm.host(|host| {
            host.scene.go_on(delta);
            if host.sounds.is_used() {
                host.sounds.go_on(delta);
            }
        });
        self.vm.update(delta, FRAME_FUEL)?;

        self.flush()
    }

    /// Hands ThorVG, and what plays its sounds, what is left to the end of a call. Whether
    /// there is any for the first.
    fn flush(&mut self) -> Result<bool, ScriptError> {
        self.vm
            .host(|host| {
                if host.sounds.is_used() {
                    host.sounds.flush();
                }
                host.scene.flush()
            })
            .map_err(ScriptError::Refused)
    }

    /// Fits the scene to the canvas. Whether it was not already.
    pub(crate) fn fit(&mut self, matrix: &[f32; 9]) -> bool {
        if self.fitted == *matrix {
            return false;
        }
        self.fitted = *matrix;
        self.vm.host(|host| host.scene.fit(matrix));

        true
    }

    #[cfg(feature = "audio")]
    pub(crate) fn sounds<R>(&mut self, with: impl FnOnce(&mut Sounds) -> R) -> R {
        self.vm.host(|host| with(&mut host.sounds))
    }

    #[cfg(feature = "script-bench")]
    fn take_counts(&mut self) -> bench::Counts {
        self.vm.host(|host| std::mem::take(&mut host.counts))
    }

    pub(crate) fn scene<R>(&mut self, with: impl FnOnce(&mut Scene) -> R) -> R {
        self.vm.host(|host| with(&mut host.scene))
    }
}
