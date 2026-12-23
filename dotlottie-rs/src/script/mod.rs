//! Runs a script: a WebAssembly module built against `wit/script.wit`, which
//! composes a scene that is drawn over the animation.

#[cfg(feature = "script-bench")]
pub mod bench;
mod check;
mod contract;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod draw_tests;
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
    size: [f32; 2],
    /// How its scene was last fitted to the canvas.
    fitted: [f32; 9],
}

impl Script {
    /// Checks, links and starts `wasm`, whose stage is `size`.
    /// Its pictures, fonts and animations are of `assets`.
    pub(crate) fn load(wasm: &[u8], size: [f32; 2], assets: Assets) -> Result<Self, ScriptError> {
        check::check(wasm)?;
        let linked = link::link_for(wasm, runtime::sharing())?;
        let scene = Scene::new(assets).map_err(ScriptError::Refused)?;
        let mut vm = Vm::new(&linked, Host::new(scene))?;
        // Gives it its first ids.
        vm.drain()?;

        // What the script's language runs of itself comes before its `init`.
        for name in [link::START, link::INITIALIZE] {
            vm.run(name, &[], START_FUEL)?;
        }
        vm.run(link::INIT, &size, START_FUEL)?;

        Ok(Self {
            vm,
            size,
            fitted: [0.0; 9],
        })
    }

    pub(crate) fn size(&self) -> [f32; 2] {
        self.size
    }

    /// Runs a frame of the script, `delta` seconds after the last. Whether
    /// there is anything to draw anew.
    pub(crate) fn update(&mut self, delta: f32) -> Result<bool, ScriptError> {
        self.vm.host(|host| host.scene.go_on(delta));
        self.vm.update(delta, FRAME_FUEL)?;

        self.vm
            .host(|host| host.scene.flush())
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

    #[cfg(feature = "script-bench")]
    fn take_counts(&mut self) -> bench::Counts {
        self.vm.host(|host| std::mem::take(&mut host.counts))
    }

    pub(crate) fn scene<R>(&mut self, with: impl FnOnce(&mut Scene) -> R) -> R {
        self.vm.host(|host| with(&mut host.scene))
    }
}
