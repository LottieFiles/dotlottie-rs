//! A linked script on wasmtime, which compiles it to the machine's own code as
//! it is loaded.

use wasmtime::{
    AsContextMut, Caller, Config, Engine, Error, Extern, Func, Global, Instance, Memory,
    MemoryType, Module, SharedMemory, Store, TypedFunc, Val,
};

use crate::scene::Refused;
use crate::script::{
    host::{close, drain, open, tell, Host, NO_STACKS, OUTSIDE},
    link::{
        kept, stack_overflow, stack_top, Script, Sharing, FUEL, JOB, MAX_LANES, PLACE, REFUEL,
        STACK, STACK_PAGES, UPDATE,
    },
    mailbox, ScriptError,
};

#[path = "lanes.rs"]
mod lanes;

use lanes::{Lanes, Round};

/// Whether the linker is to check that each access is in the memory: the engine
/// does.
pub(crate) const CHECKS_ACCESS: bool = false;

/// Bytes of the stack a script's calls have. That of a thread is 512 KB on macOS, but for
/// the first, and what the player does for the script is to fit too: 256 groups in each
/// other take ThorVG some 90 KB. One that takes more is stopped, and not the app. One that
/// has jobs has half of it, and a job the other half: that thread does some of them too.
const MAX_STACK: usize = 256 << 10;

pub(crate) fn sharing() -> Sharing {
    Sharing::Imported { is_shared: true }
}

/// A script's memory. That of one with jobs is of all its threads.
enum Bytes {
    Own(Memory),
    Shared(SharedMemory),
}

struct Data {
    host: Host,
    /// `None` until the module is instantiated, which runs none of it.
    memory: Option<Bytes>,
    /// Why a call of the script was refused.
    refused: Option<Refused>,
    jobs: Option<Jobs>,
    /// What stopped a job.
    stopped: Option<ScriptError>,
}

/// What a script that has jobs has besides.
struct Jobs {
    fuel: Global,
    globals: Vec<Global>,
    lanes: Lanes,
}

/// What an instance for another thread is made of.
#[derive(Clone)]
pub(crate) struct Seed {
    engine: Engine,
    memory: SharedMemory,
    module: Module,
}

pub(crate) type Globals = Vec<Val>;

/// What the engine needs of a thread that runs jobs: nothing.
pub(crate) struct ThreadEnv;

impl ThreadEnv {
    #[allow(clippy::unnecessary_wraps, reason = "of another engine it may fail")]
    pub(crate) fn new() -> Option<Self> {
        Some(Self)
    }
}

/// An instance that runs jobs.
pub(crate) struct Lane {
    fuel: Global,
    globals: Vec<Global>,
    index: u32,
    job: TypedFunc<i32, ()>,
    stack: Option<Global>,
    store: Store<()>,
}

impl Lane {
    fn new(seed: &Seed, index: u32) -> Result<Self, ScriptError> {
        let mut store = Store::new(&seed.engine, ());
        let flush = Func::wrap(&mut store, || -> Result<i32, Error> {
            Err(Error::msg("a job called the player"))
        });
        let imports: Vec<Extern> = (seed.module.imports())
            .map(|import| match import.ty().func() {
                Some(_) => flush.into(),
                None => seed.memory.clone().into(),
            })
            .collect();
        let instance = Instance::new(&mut store, &seed.module, &imports).map_err(uncompiled)?;
        let mut global = |name: &str| instance.get_global(&mut store, name);
        let fuel = global(FUEL).ok_or(ScriptError::MissingExport(FUEL))?;
        let stack = global(STACK);
        let globals = (0..).map_while(|nth| global(&kept(nth))).collect();
        let job = instance.get_typed_func(&mut store, JOB);

        Ok(Self {
            fuel,
            globals,
            index,
            job: job.map_err(uncompiled)?,
            stack,
            store,
        })
    }

    /// Runs one job, and answers what is left of `fuel`.
    fn job(&mut self, round: &Round, nth: u32, fuel: i32) -> Result<i32, ScriptError> {
        let store = &mut self.store;
        let top = stack_top(round.stacks, self.index);
        let mut run = || {
            for (global, value) in self.globals.iter().zip(&round.globals) {
                global.set(&mut *store, *value)?;
            }
            if let Some(stack) = self.stack {
                stack.set(&mut *store, Val::I32(top as i32))?;
            }
            self.fuel.set(&mut *store, Val::I32(fuel))?;
            self.job.call(&mut *store, nth as i32)
        };
        let ran = run();
        let left = self.fuel.get(&mut *store).i32().unwrap_or(-1);
        let stack = self.stack.and_then(|stack| stack.get(&mut *store).i32());

        match ran {
            Ok(()) => Ok(left),
            Err(_) if left < 0 => Err(ScriptError::OutOfFuel),
            Err(error) => Err(stack
                .and_then(|stack| stack_overflow(stack as u32, top))
                .unwrap_or_else(|| ScriptError::Trap(format!("{:#}", error.root_cause())))),
        }
    }
}

pub(crate) struct Vm {
    fuel: Global,
    instance: Instance,
    refuel: TypedFunc<i32, ()>,
    store: Store<Data>,
    update: TypedFunc<(f32, i32), ()>,
}

/// All of a memory that threads share.
///
/// # Safety
/// No job runs, and none is started while the answer is used.
unsafe fn all(memory: &mut SharedMemory) -> &mut [u8] {
    let cells = memory.data();
    // SAFETY: as the caller says, no other thread has it.
    unsafe { std::slice::from_raw_parts_mut(cells.as_ptr().cast_mut().cast(), cells.len()) }
}

/// Does what is on the tape, and the jobs it asks for.
fn flush(mut store: impl AsContextMut<Data = Data>) -> Result<u32, Refused> {
    let answer = match store.as_context_mut().data_mut().memory.take() {
        None => return Err(OUTSIDE),
        Some(Bytes::Own(memory)) => {
            let (bytes, data) = memory.data_and_store_mut(&mut store);
            data.memory = Some(Bytes::Own(memory));
            drain(&mut data.host, bytes)
        }
        Some(Bytes::Shared(mut memory)) => {
            let mut context = store.as_context_mut();
            let data = context.data_mut();
            // SAFETY: jobs run only in `run_jobs`.
            let answer = drain(&mut data.host, unsafe { all(&mut memory) });
            data.memory = Some(Bytes::Shared(memory));
            answer
        }
    }?;
    if answer.jobs > 0 {
        run_jobs(store, answer.jobs)?;
    }

    Ok(answer.number)
}

fn run_jobs(mut store: impl AsContextMut<Data = Data>, count: u32) -> Result<(), Refused> {
    const FAILED: Refused = "jobs that did not end";

    let mut context = store.as_context_mut();
    let data = context.data_mut();
    let Some(mut jobs) = data.jobs.take() else {
        return Err("jobs in its start");
    };
    let mut memory = match &data.memory {
        Some(Bytes::Shared(memory)) => memory.clone(),
        _ => return Err(OUTSIDE),
    };
    if !jobs.lanes.has_stacks() {
        // What the script has of memory is below, so nothing of it is there.
        let pages = memory.grow(u64::from(MAX_LANES * STACK_PAGES));
        let pages = pages.map_err(|_| NO_STACKS)? as u32;
        jobs.lanes.place((pages << 16) - mailbox::SIZE);
    }
    let fuel = jobs.fuel.get(&mut store).i32().unwrap_or(-1);
    // SAFETY: no job runs.
    let left = close(unsafe { all(&mut memory) });
    // SAFETY: the script waits for this, and grows no memory from a job.
    let ran = unsafe {
        jobs.lanes.run(count, fuel, |kept| {
            kept.clear();
            kept.extend(jobs.globals.iter().map(|global| global.get(&mut store)));
        })
    };
    // SAFETY: all jobs are done.
    open(unsafe { all(&mut memory) }, left);
    let after = *ran.as_ref().unwrap_or(&-1);
    let is_set = jobs.fuel.set(&mut store, Val::I32(after));
    let mut context = store.as_context_mut();
    let data = context.data_mut();
    data.jobs = Some(jobs);
    data.stopped = ran.err();

    match (&data.stopped, is_set) {
        (None, Ok(())) => Ok(()),
        _ => Err(FAILED),
    }
}

fn uncompiled(error: Error) -> ScriptError {
    ScriptError::Compile(format!("{error:#}"))
}

impl Vm {
    /// Compiles and instantiates a linked module. None of it has run.
    pub(crate) fn new(linked: &Script, host: Host) -> Result<Self, ScriptError> {
        let mut config = Config::new();
        let has_jobs = linked.jobs.is_some();
        // No handler of signals is installed: an app's crash reporter has its
        // own. Every access is compared with the memory's end instead.
        config
            .signals_based_traps(false)
            .macos_use_mach_ports(false)
            .max_wasm_stack(if has_jobs { MAX_STACK / 2 } else { MAX_STACK })
            .shared_memory(has_jobs);
        let engine = Engine::new(&config).map_err(uncompiled)?;
        let module = Module::new(&engine, &linked.code).map_err(uncompiled)?;
        let data = Data {
            host,
            memory: None,
            refused: None,
            jobs: None,
            stopped: None,
        };
        let mut store = Store::new(&engine, data);
        let shared = linked.jobs.map(|[least, most]| {
            SharedMemory::new(&engine, MemoryType::shared(least, most)).map_err(uncompiled)
        });
        let shared = shared.transpose()?;
        // Every function a linked module imports is this one.
        let answer = Func::wrap(&mut store, |mut caller: Caller<'_, Data>| {
            flush(&mut caller)
                .map(|answer| answer as i32)
                .map_err(|why| {
                    caller.data_mut().refused = Some(why);
                    Error::msg(why)
                })
        });
        let mut imports: Vec<Extern> = Vec::new();
        for import in module.imports() {
            imports.push(match (&shared, import.ty().func()) {
                (Some(memory), None) => memory.clone().into(),
                _ => answer.into(),
            });
        }
        let instance = Instance::new(&mut store, &module, &imports).map_err(uncompiled)?;
        let fuel = instance.get_global(&mut store, FUEL);
        let fuel = fuel.ok_or(ScriptError::MissingExport(FUEL))?;
        if let Some(memory) = shared {
            let place = instance.get_typed_func::<(), ()>(&mut store, PLACE);
            place
                .and_then(|place| place.call(&mut store, ()))
                .map_err(|error| ScriptError::Trap(format!("{:#}", error.root_cause())))?;
            let globals = (0..).map_while(|nth| instance.get_global(&mut store, &kept(nth)));
            let globals = globals.collect();
            let seed = Seed {
                engine,
                memory: memory.clone(),
                module,
            };
            let data = store.data_mut();
            data.memory = Some(Bytes::Shared(memory));
            data.jobs = Some(Jobs {
                fuel,
                globals,
                lanes: Lanes::new(seed)?,
            });
        } else {
            let memory = instance.get_memory(&mut store, "memory");
            store.data_mut().memory = memory.map(Bytes::Own);
        }

        Ok(Self {
            fuel,
            refuel: instance
                .get_typed_func(&mut store, REFUEL)
                .map_err(uncompiled)?,
            update: instance
                .get_typed_func(&mut store, UPDATE)
                .map_err(uncompiled)?,
            instance,
            store,
        })
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.store.data_mut().host)
    }

    /// The number at an address of the script's.
    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (crate::script::mailbox::SIZE + at) as usize;
        let read = |memory: &[u8]| u32::from_le_bytes(memory[at..at + 4].try_into().unwrap());
        match self.store.data().memory.as_ref().unwrap() {
            Bytes::Own(memory) => read(memory.data(&self.store)),
            // SAFETY: no job runs.
            Bytes::Shared(memory) => read(unsafe { all(&mut memory.clone()) }),
        }
    }

    /// Does what is on the tape.
    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        flush(&mut self.store)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    /// Puts `words` at `at` of the mailbox.
    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        let told = match &self.store.data().memory {
            None => Err(OUTSIDE),
            Some(Bytes::Own(memory)) => {
                let memory = *memory;
                tell(memory.data_mut(&mut self.store), at, words)
            }
            // SAFETY: no job runs.
            Some(Bytes::Shared(memory)) => tell(unsafe { all(&mut memory.clone()) }, at, words),
        };

        told.map_err(ScriptError::Refused)
    }

    /// Runs what is exported as `name`, if anything is, with at most `fuel`,
    /// and does what it asked for.
    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        let Some(function) = self.instance.get_func(&mut self.store, name) else {
            return Ok(());
        };
        let args: Vec<_> = args.iter().map(|arg| Val::F32(arg.to_bits())).collect();
        let ran = self
            .refuel
            .call(&mut self.store, fuel)
            .and_then(|()| function.call(&mut self.store, &args, &mut []));

        self.finish(ran)
    }

    /// Runs a frame.
    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        let ran = self.update.call(&mut self.store, (delta, fuel));

        self.finish(ran)
    }

    fn finish(&mut self, ran: Result<(), Error>) -> Result<(), ScriptError> {
        let Err(error) = ran else {
            return self.drain();
        };
        if let Some(why) = self.store.data_mut().stopped.take() {
            return Err(why);
        }
        if let Some(why) = self.store.data_mut().refused.take() {
            return Err(ScriptError::Refused(why));
        }

        Err(match self.fuel.get(&mut self.store) {
            Val::I32(..0) => ScriptError::OutOfFuel,
            _ => ScriptError::Trap(format!("{error:#}")),
        })
    }
}
