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
// Only a file lists any. Without those there is nothing to set.
#[cfg_attr(not(feature = "dotlottie"), allow(dead_code))]
mod inputs;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod inputs_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod job_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod kind_tests;
mod link;
mod mailbox;
mod runtime;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod simd_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod slot_tests;
mod system;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod system_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod version_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod worker_tests;
mod workers;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::assets::Assets;
#[cfg(feature = "script-gpu")]
pub(crate) use crate::gpu::Gpu;
use crate::scene::Scene;
use crate::sound::{Output, Sounds};
use device::Device;
pub use device::InputEvent;
use host::Host;
pub use inputs::InputValue;
pub(crate) use inputs::Inputs;
#[cfg(feature = "dotlottie")]
pub(crate) use inputs::Kept;
use runtime::Vm;
pub(crate) use system::{random, Log};

/// What a script may spend as it starts, if there is a limit. One pays for some 32
/// instructions, see `link.rs`.
const START_FUEL: i32 = 1 << 28;
/// And in a frame, with all of its jobs. It is there to stop a script that would not end, and
/// not to hold one to its time: one that computes every pixel spends more than half of it. How
/// long one without an end takes to be stopped is in `benches/script/RESULTS.md`.
const FRAME_FUEL: i32 = 1 << 28;

/// And in a worker, for a message: twice as much as in a frame.
const MESSAGE_FUEL: i32 = 1 << 29;

/// Whether what a script does is counted, see [`set_script_limit`].
static IS_LIMITED: AtomicBool = AtomicBool::new(false);

/// Whether a script that does not return is stopped, which it is not unless this is called. It
/// then holds the thread that calls it for ever. If it is one of its workers, that thread is lost
/// to the scripts of all players. Turn it on to play files of
/// people that you do not trust: counting what a script does takes some 3 to 10% of its time. It
/// is for the scripts of all players that are loaded from then on.
pub fn set_script_limit(is_on: bool) {
    IS_LIMITED.store(is_on, Ordering::Relaxed);
}

/// Has the scripts of all players run their jobs on at most `count` threads, with the one that
/// a player is on, and their workers on one less, but at least on one. There are never more
/// than 8 of each, nor than there are cores, which is how many there are unless this is
/// called.
pub fn set_script_threads(count: u32) {
    runtime::THREADS.store(count.max(1), Ordering::Relaxed);
}

#[cfg(all(target_arch = "wasm32", feature = "wasm-bindgen-api"))]
pub(crate) use runtime::set_threads_url;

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
    #[error("the script imports `{0}`, which is not of the player's")]
    UnknownImport(String),
    /// Only another major version is: a script for a later minor one runs.
    #[error("the script is for another version of the player, as it names `{0}`")]
    OtherVersion(String),
    /// It was loaded, and stopped as it called this. `system.has` tells a script beforehand.
    #[error("the script called `{0}`, which this player does not have")]
    UnknownFunction(String),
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

/// What a script is given besides its module.
pub(crate) struct Given {
    /// Its pictures, fonts, animations and sounds.
    pub(crate) assets: Assets,
    /// What plays the last of those.
    pub(crate) output: Output,
    /// What an app is to set.
    pub(crate) inputs: Box<Inputs>,
    pub(crate) log: Log,
    pub(crate) seed: u32,
    /// The `WGPUDevice` that it draws with, which is ThorVG's, or null if there is none.
    #[cfg(feature = "script-gpu")]
    pub(crate) gpu: *mut std::ffi::c_void,
}

impl Given {
    #[cfg(any(test, feature = "script-bench"))]
    pub(crate) fn new(assets: Assets) -> Self {
        Self {
            assets,
            output: Output::new(0.0),
            inputs: Box::default(),
            log: Log::default(),
            seed: 1,
            #[cfg(feature = "script-gpu")]
            gpu: std::ptr::null_mut(),
        }
    }
}

/// A script that was loaded, and its scene.
pub(crate) struct Script {
    vm: Vm,
    /// What it is told next, if it asks for the device.
    device: Option<Device>,
    /// What it shares with the app. The host has them while it runs.
    inputs: Option<Box<Inputs>>,
    /// Whether it has anything to do with them.
    has_inputs: bool,
    has_workers: bool,
    /// The functions it imports that this player does not have.
    missing: Vec<String>,
    size: [f32; 2],
    /// How its scene was last fitted to the canvas.
    fitted: [f32; 9],
}

impl Script {
    /// [`Self::load_on`] a canvas that shows just the stage.
    #[cfg(any(test, feature = "script-bench"))]
    pub(crate) fn load(wasm: &[u8], size: [f32; 2], assets: Assets) -> Result<Self, ScriptError> {
        const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        Self::load_on(wasm, size, Given::new(assets), &PLAIN, size)
    }

    /// Checks, links and starts `wasm`, whose stage is `size` and is on the canvas as
    /// `matrix` says.
    pub(crate) fn load_on(
        wasm: &[u8],
        size: [f32; 2],
        given: Given,
        matrix: &[f32; 9],
        canvas: [f32; 2],
    ) -> Result<Self, ScriptError> {
        let Given {
            assets,
            output,
            inputs,
            log,
            seed,
            #[cfg(feature = "script-gpu")]
            gpu,
        } = given;
        check::check(wasm)?;
        let linked = link::link_for(wasm, runtime::sharing())?;
        let sounds = Sounds::new(assets.clone(), output);
        let scene = Scene::new(assets).map_err(ScriptError::Refused)?;
        #[cfg_attr(not(feature = "script-gpu"), allow(unused_mut))]
        let mut host = Host::new(scene, sounds, log, seed);
        #[cfg(feature = "script-gpu")]
        {
            // SAFETY: it is alive, as the player draws with it.
            host.gpu = unsafe { Gpu::new(gpu) };
        }
        let mut script = Self {
            vm: Vm::new(&linked, host)?,
            device: linked.has_device.then(Device::new),
            inputs: Some(inputs),
            has_inputs: linked.has_inputs,
            has_workers: linked.has_workers,
            missing: linked.missing,
            size,
            fitted: [0.0; 9],
        };
        // Gives it its first ids.
        script.vm.drain()?;
        if script.has_inputs {
            let Self { vm, inputs, .. } = &mut script;
            let inputs = inputs.as_mut();
            let told = inputs.and_then(|of| of.start(|at, words| vm.tell(at, words)));
            told.transpose()?;
        }
        script.tell_device(matrix, canvas)?;

        // What the script's language runs of itself comes before its `init`.
        for name in [link::START, link::INITIALIZE] {
            script.run(|vm| vm.run(name, &[], START_FUEL))?;
        }
        script.run(|vm| vm.run(link::INIT, &size, START_FUEL))?;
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

    /// Tells the script of what the app set and of the events since this was last called,
    /// and what of its stage a canvas of that size shows, on which it is as `matrix` says.
    pub(crate) fn tell(&mut self, matrix: &[f32; 9], canvas: [f32; 2]) -> Result<(), ScriptError> {
        let Self { vm, inputs, .. } = self;
        let due = inputs.as_mut().filter(|inputs| inputs.is_due());
        if let Some(inputs) = due.filter(|_| self.has_inputs) {
            inputs.tell(|at, words| vm.tell(at, words))?;
        }

        self.tell_device(matrix, canvas)
    }

    /// Runs the script, with its inputs lent to the host meanwhile.
    fn run<R>(
        &mut self,
        run: impl FnOnce(&mut Vm) -> Result<R, ScriptError>,
    ) -> Result<R, ScriptError> {
        let Self { vm, inputs, .. } = self;
        if self.has_inputs {
            vm.host(|host| host.inputs = inputs.take());
        }
        let ran = run(vm);
        if self.has_inputs {
            *inputs = vm.host(|host| host.inputs.take());
        }

        ran.map_err(|why| {
            let missed = vm.host(|host| host.missed.take());
            let name = missed.and_then(|nth| self.missing.get(nth as usize));
            name.map_or(why, |name| ScriptError::UnknownFunction(name.clone()))
        })
    }

    /// What it shares with the app.
    #[cfg_attr(not(feature = "dotlottie"), allow(dead_code))]
    pub(crate) fn inputs(&self) -> Option<&Inputs> {
        self.inputs.as_deref()
    }

    #[cfg_attr(not(feature = "dotlottie"), allow(dead_code))]
    pub(crate) fn inputs_mut(&mut self) -> Option<&mut Inputs> {
        self.inputs.as_deref_mut()
    }

    fn tell_device(&mut self, matrix: &[f32; 9], canvas: [f32; 2]) -> Result<(), ScriptError> {
        let Self { vm, device, .. } = self;
        let told = device.as_mut().and_then(|device| {
            device.tell(matrix, canvas, |words| vm.tell(mailbox::DEVICE, words))
        });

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
        if self.has_workers {
            let answered = self.vm.host(|host| host.workers.collect())?;
            self.vm.tell(mailbox::ANSWERED, &[answered])?;
        }
        self.run(|vm| vm.update(delta, FRAME_FUEL))?;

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
                let is_drawn = host.flush_gpu();
                Ok(host.scene.flush()? || is_drawn)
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
