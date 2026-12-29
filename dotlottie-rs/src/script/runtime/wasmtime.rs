use std::sync::Arc;

use wasmtime::{
    AsContextMut, Caller, Config, Engine, Error, Extern, Func, Global, Instance, Memory,
    MemoryType, Module, SharedMemory, Store, TypedFunc, Val,
};

use crate::scene::Refused;
use crate::script::{
    host::{close, drain, open, tell, Host, OUTSIDE},
    link::{
        kept, stack_overflow, stack_top, stacks, Script, Sharing, FUEL, INITIALIZE, JOB, MESSAGE,
        PLACE, REFUEL, ROOM, STACK, START, UPDATE,
    },
    mailbox, ScriptError,
};

#[path = "lanes.rs"]
mod lanes;
#[path = "crew.rs"]
pub(crate) mod workers;

use lanes::{Lanes, Round};
use workers::Answers;

const MAX_STACK: usize = 256 << 10;

pub(crate) const fn sharing() -> Sharing {
    Sharing::Imported { is_shared: true }
}

enum Bytes {
    Own(Memory),
    Shared(SharedMemory),
}

struct Data {
    host: Host,
    memory: Option<Bytes>,
    refused: Option<Refused>,
    jobs: Option<Jobs>,
    stopped: Option<ScriptError>,
}

struct Jobs {
    fuel: Global,
    globals: Vec<Global>,
    lanes: Lanes,
}

#[derive(Clone)]
pub(crate) struct Seed {
    engine: Engine,
    memory: SharedMemory,
    module: Module,
}

pub(crate) type Globals = Vec<Val>;

pub(crate) struct ThreadEnv;

impl ThreadEnv {
    #[allow(clippy::unnecessary_wraps, reason = "of another engine it may fail")]
    pub(crate) fn new() -> Option<Self> {
        Some(Self)
    }
}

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

#[derive(Clone)]
pub(crate) struct Program {
    engine: Engine,
    module: Module,
    shared: Option<[u32; 2]>,
}

struct Apart {
    answers: Arc<Answers>,
    memory: Option<Bytes>,
    refused: Option<Refused>,
}

pub(crate) struct WorkerVm {
    fuel: Global,
    limit: i32,
    message: TypedFunc<(i32, i32), ()>,
    refuel: TypedFunc<i32, ()>,
    room: TypedFunc<(i32, i32, i32, i32), i32>,
    store: Store<Apart>,
}

fn with_memory<R>(
    mut store: impl AsContextMut<Data = Apart>,
    with: impl FnOnce(&Apart, &mut [u8]) -> Result<R, Refused>,
) -> Result<R, Refused> {
    let mut context = store.as_context_mut();
    let memory = context.data_mut().memory.take();
    let mut memory = memory.ok_or(OUTSIDE)?;
    let done = match &mut memory {
        Bytes::Own(memory) => {
            let (bytes, apart) = memory.data_and_store_mut(&mut context);
            with(apart, bytes)
        }
        Bytes::Shared(memory) => with(context.data(), unsafe { all(memory) }),
    };
    context.data_mut().memory = Some(memory);

    done
}

impl WorkerVm {
    fn new(program: &Program, answers: Arc<Answers>, limit: i32) -> Result<Self, ScriptError> {
        let Program { engine, module, .. } = program;
        let apart = Apart {
            answers,
            memory: None,
            refused: None,
        };
        let mut store = Store::new(engine, apart);
        let shared = program.shared.map(|[least, most]| {
            SharedMemory::new(engine, MemoryType::shared(least, most)).map_err(uncompiled)
        });
        let shared = shared.transpose()?;
        let answer = Func::wrap(&mut store, |mut caller: Caller<'_, Apart>| {
            let heard = with_memory(&mut caller, |apart, memory| apart.answers.hear(memory));
            heard.map(|()| 0_i32).map_err(|why| {
                caller.data_mut().refused = Some(why);
                Error::msg(why)
            })
        });
        let imports: Vec<Extern> = (module.imports())
            .map(|import| match (&shared, import.ty().func()) {
                (Some(memory), None) => memory.clone().into(),
                _ => answer.into(),
            })
            .collect();
        let instance = Instance::new(&mut store, module, &imports).map_err(uncompiled)?;
        let own = instance.get_memory(&mut store, "memory").map(Bytes::Own);
        let is_shared = shared.is_some();
        store.data_mut().memory = shared.map(Bytes::Shared).or(own);
        let fuel = instance.get_global(&mut store, FUEL);
        let mut vm = Self {
            fuel: fuel.ok_or(ScriptError::MissingExport(FUEL))?,
            limit,
            message: (instance.get_typed_func(&mut store, MESSAGE)).map_err(uncompiled)?,
            refuel: (instance.get_typed_func(&mut store, REFUEL)).map_err(uncompiled)?,
            room: (instance.get_typed_func(&mut store, ROOM)).map_err(uncompiled)?,
            store,
        };
        for name in [is_shared.then_some(PLACE), Some(START), Some(INITIALIZE)] {
            let function = name.and_then(|name| instance.get_func(&mut vm.store, name));
            if let Some(function) = function {
                vm.run(|store| function.call(store, &[], &mut []))?;
            }
        }

        Ok(vm)
    }

    fn message(&mut self, message: &[u8]) -> Result<(), ScriptError> {
        let len = message.len() as i32;
        let (room, take) = (self.room.clone(), self.message.clone());
        let at = self.run(|store| room.call(store, (0, 0, 1, len)))?;
        let put = with_memory(&mut self.store, |_, memory| {
            let own = memory.get_mut(mailbox::SIZE as usize..).ok_or(OUTSIDE)?;
            let room = own.get_mut(at as u32 as usize..);
            room.and_then(|room| room.get_mut(..message.len()))
                .ok_or(OUTSIDE)?
                .copy_from_slice(message);
            Ok(())
        });
        put.map_err(ScriptError::Refused)?;

        self.run(|store| take.call(store, (at, len)))
    }

    fn run<R>(
        &mut self,
        run: impl FnOnce(&mut Store<Apart>) -> Result<R, Error>,
    ) -> Result<R, ScriptError> {
        let ran = self.refuel.call(&mut self.store, self.limit);
        let ran = ran.and_then(|()| run(&mut self.store));
        if let Some(why) = self.store.data_mut().refused.take() {
            return Err(ScriptError::Refused(why));
        }
        let answer = ran.map_err(|error| match self.fuel.get(&mut self.store) {
            Val::I32(..0) => ScriptError::OutOfFuel,
            _ => ScriptError::Trap(format!("in a worker, {:#}", error.root_cause())),
        })?;
        with_memory(&mut self.store, |_, memory| workers::is_apart(memory))
            .map_err(ScriptError::Refused)?;

        Ok(answer)
    }
}

pub(crate) struct Vm {
    fuel: Global,
    instance: Instance,
    refuel: TypedFunc<i32, ()>,
    store: Store<Data>,
    update: TypedFunc<(f32, i32), ()>,
}

unsafe fn all(memory: &mut SharedMemory) -> &mut [u8] {
    let cells = memory.data();
    unsafe { std::slice::from_raw_parts_mut(cells.as_ptr().cast_mut().cast(), cells.len()) }
}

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
    jobs.lanes.place(stacks(memory.data_size()));
    let fuel = jobs.fuel.get(&mut store).i32().unwrap_or(-1);
    let left = close(unsafe { all(&mut memory) });
    let ran = unsafe {
        jobs.lanes.run(count, fuel, |kept| {
            kept.clear();
            kept.extend(jobs.globals.iter().map(|global| global.get(&mut store)));
        })
    };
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
    pub(crate) fn new(linked: &Script, host: Host) -> Result<Self, ScriptError> {
        let mut config = Config::new();
        let has_jobs = linked.jobs.is_some();
        config
            .signals_based_traps(false)
            .macos_use_mach_ports(false)
            .max_wasm_stack(if has_jobs { MAX_STACK / 2 } else { MAX_STACK })
            .shared_memory(has_jobs);
        let engine = Engine::new(&config).map_err(uncompiled)?;
        let module = Module::new(&engine, &linked.code).map_err(uncompiled)?;
        let mut host = host;
        if linked.has_workers {
            host.workers.have(Program {
                engine: engine.clone(),
                module: module.clone(),
                shared: linked.jobs,
            });
        }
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

    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (crate::script::mailbox::SIZE + at) as usize;
        let read = |memory: &[u8]| u32::from_le_bytes(memory[at..at + 4].try_into().unwrap());
        match self.store.data().memory.as_ref().unwrap() {
            Bytes::Own(memory) => read(memory.data(&self.store)),
            Bytes::Shared(memory) => read(unsafe { all(&mut memory.clone()) }),
        }
    }

    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        flush(&mut self.store)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        let told = match &self.store.data().memory {
            None => Err(OUTSIDE),
            Some(Bytes::Own(memory)) => {
                let memory = *memory;
                tell(memory.data_mut(&mut self.store), at, words)
            }
            Some(Bytes::Shared(memory)) => tell(unsafe { all(&mut memory.clone()) }, at, words),
        };

        told.map_err(ScriptError::Refused)
    }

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
