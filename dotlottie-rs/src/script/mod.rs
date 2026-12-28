mod check;
mod contract;
mod device;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod device_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod draw_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod file_tests;
mod host;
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
mod whole_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod worker_tests;
mod workers;

use std::sync::atomic::Ordering;

use crate::assets::Assets;
use crate::gpu::{self, Gpu};
use crate::scene::Scene;
use crate::sound::{Output, Sounds};
use device::Device;
pub use device::InputEvent;
use host::Host;
pub use inputs::InputValue;
pub(crate) use inputs::Inputs;
pub(crate) use inputs::Kept;
use runtime::Vm;
pub(crate) use system::{random, Log};

pub(crate) const LIMIT: u32 = 1 << 28;

fn fuel(limit: u32) -> i32 {
    match limit {
        0 => i32::MAX,
        limit => i32::try_from(limit).unwrap_or(i32::MAX),
    }
}

pub fn set_script_threads(count: u32) {
    runtime::THREADS.store(count.max(1), Ordering::Relaxed);
}

#[cfg(target_arch = "wasm32")]
pub(crate) use runtime::set_threads_url;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ScriptError {
    #[error("not a WebAssembly module: {0}")]
    Malformed(&'static str),
    #[error("the script has {0}")]
    Unsupported(&'static str),
    #[error("the script needs SIMD, which this player does not have")]
    SimdUnsupported,
    #[error("the script imports `{0}`, which is not of the player's")]
    UnknownImport(String),
    #[error("the script is for another version of the player, as it names `{0}`")]
    OtherVersion(String),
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

pub(crate) struct Given {
    pub(crate) assets: Assets,
    pub(crate) output: Output,
    pub(crate) inputs: Box<Inputs>,
    pub(crate) log: Log,
    pub(crate) seed: u32,
    pub(crate) limit: u32,
    pub(crate) gpu: gpu::Source,
}

impl Given {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn new(assets: Assets) -> Self {
        Self {
            assets,
            output: Output::new(0.0),
            inputs: Box::default(),
            log: Log::default(),
            seed: 1,
            limit: LIMIT,
            gpu: gpu::Source::default(),
        }
    }
}

pub(crate) struct Script {
    vm: Vm,
    device: Option<Device>,
    inputs: Option<Box<Inputs>>,
    has_inputs: bool,
    has_workers: bool,
    missing: Vec<String>,
    size: [f32; 2],
    fuel: i32,
    fitted: ([f32; 9], [f32; 2]),
}

impl Script {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn load(wasm: &[u8], size: [f32; 2], assets: Assets) -> Result<Self, ScriptError> {
        const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        Self::load_on(wasm, size, Given::new(assets), &PLAIN, size)
    }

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
            limit,
            gpu,
        } = given;
        check::check(wasm)?;
        let linked = link::link(wasm, runtime::can_share(), limit != 0)?;
        let sounds = Sounds::new(assets.clone(), output);
        let scene = Scene::new(assets).map_err(ScriptError::Refused)?;
        let mut host = Host::new(scene, sounds, log, seed);
        host.gpu = Gpu::new(gpu);
        host.workers.set_fuel(fuel(limit));
        let mut script = Self {
            vm: Vm::new(&linked, host)?,
            device: linked.has_device.then(Device::new),
            inputs: Some(inputs),
            has_inputs: linked.has_inputs,
            has_workers: linked.has_workers,
            missing: linked.missing,
            size,
            fuel: fuel(limit),
            fitted: ([0.0; 9], [0.0; 2]),
        };
        script.vm.drain()?;
        if script.has_inputs {
            let Self { vm, inputs, .. } = &mut script;
            let inputs = inputs.as_mut();
            let told = inputs.and_then(|of| of.start(|at, words| vm.tell(at, words)));
            told.transpose()?;
        }
        script.tell_device(matrix, canvas)?;

        let fuel = script.fuel;
        for name in [link::START, link::INITIALIZE] {
            script.run(|vm| vm.run(name, &[], fuel))?;
        }
        script.run(|vm| vm.run(link::INIT, &size, fuel))?;
        script.flush()?;

        Ok(script)
    }

    pub(crate) fn push(&mut self, event: &InputEvent) {
        if let Some(device) = &mut self.device {
            device.push(event);
        }
    }

    pub(crate) fn tell(&mut self, matrix: &[f32; 9], canvas: [f32; 2]) -> Result<(), ScriptError> {
        let Self { vm, inputs, .. } = self;
        let due = inputs.as_mut().filter(|inputs| inputs.is_due());
        if let Some(inputs) = due.filter(|_| self.has_inputs) {
            inputs.tell(|at, words| vm.tell(at, words))?;
        }

        self.tell_device(matrix, canvas)
    }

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

    pub(crate) fn inputs(&self) -> Option<&Inputs> {
        self.inputs.as_deref()
    }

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

    pub(crate) fn set_limit(&mut self, limit: u32) {
        self.fuel = fuel(limit);
        self.vm.host(|host| host.workers.set_fuel(fuel(limit)));
    }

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
        let fuel = self.fuel;
        self.run(|vm| vm.update(delta, fuel))?;

        self.flush()
    }

    fn flush(&mut self) -> Result<bool, ScriptError> {
        self.vm
            .host(|host| {
                if host.sounds.is_used() {
                    host.sounds.flush();
                }
                let is_drawn = host.flush_gpu()?;
                Ok(host.scene.flush()? || is_drawn)
            })
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn fit(&mut self, matrix: &[f32; 9], canvas: [f32; 2]) -> bool {
        if self.fitted == (*matrix, canvas) {
            return false;
        }
        self.fitted = (*matrix, canvas);
        self.vm.host(|host| host.scene.fit(matrix));

        true
    }

    #[cfg(feature = "audio")]
    pub(crate) fn sounds<R>(&mut self, with: impl FnOnce(&mut Sounds) -> R) -> R {
        self.vm.host(|host| with(&mut host.sounds))
    }

    pub(crate) fn scene<R>(&mut self, with: impl FnOnce(&mut Scene) -> R) -> R {
        self.vm.host(|host| with(&mut host.scene))
    }
}
