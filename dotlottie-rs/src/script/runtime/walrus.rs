//! A linked script on Walrus, which compiles it to the machine's own code as it is loaded, or
//! interprets it where the system gives no memory for code. `deps/walrus/` has what is called
//! of it. It is an experiment, to have on Android what is as fast as wasmtime is and smaller.

use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr, CString},
    ptr,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use crate::scene::Refused;
use crate::script::{
    host::{close, drain, open, tell, Host, NO_STACKS, OUTSIDE},
    link::{
        stack_overflow, stack_top, Script, Sharing, FUEL, INITIALIZE, JOB, MAX_LANES, MESSAGE,
        REFUEL, ROOM, STACK as STACK_POINTER, STACK_PAGES, START, UPDATE,
    },
    mailbox, ScriptError, MESSAGE_FUEL, START_FUEL,
};

#[path = "lanes.rs"]
mod lanes;
#[path = "crew.rs"]
pub(crate) mod workers;

use lanes::{Lanes, Round};
use workers::Answers;

#[allow(dead_code, non_camel_case_types)]
#[allow(clippy::all)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/walrus.rs"));
}

/// Whether the linker is to check that each access is in the memory: the engine
/// does.
pub(crate) const CHECKS_ACCESS: bool = false;

/// Bytes of the thread's stack that a script's calls have, as on wasmtime. One that has jobs has
/// half of it, and a job the other half: that thread does some of them too.
const MAX_STACK: usize = 256 << 10;

pub(crate) fn sharing() -> Sharing {
    Sharing::Lent
}

/// Whose instance it is that calls the player.
enum Owner {
    Script(*const Shared),
    Worker(*const Apart),
    Job,
}

struct Shared {
    host: RefCell<Host>,
    /// The instance of the script. Null until it is made, which runs none of it.
    instance: Cell<*mut ffi::dotlottie_walrus_instance>,
    /// Why a call of the script was refused.
    refused: Cell<Option<Refused>>,
    fuel: Cell<*mut i32>,
    /// `None` if it has no jobs.
    lanes: RefCell<Option<Lanes>>,
    /// What stopped a job.
    stopped: Cell<Option<ScriptError>>,
}

/// Has one thread at a time make an instance, or free one.
fn making() -> MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a call of the engine writes, if it fails, of why it did.
struct Why([c_char; 128]);

impl Why {
    const fn new() -> Self {
        Self([0; 128])
    }

    fn room(&mut self) -> (*mut c_char, usize) {
        (self.0.as_mut_ptr(), self.0.len())
    }

    fn said(&self) -> String {
        // SAFETY: the engine ends what it writes there, and it is zeros otherwise.
        unsafe { CStr::from_ptr(self.0.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }
}

/// A module, for as long as any instance of it is there.
struct Compiled {
    module: *mut ffi::dotlottie_walrus_module,
    has_jobs: bool,
}

// SAFETY: it is changed only as instances of it are made and freed, by one thread at a time.
unsafe impl Send for Compiled {}
// SAFETY: as above.
unsafe impl Sync for Compiled {}

impl Compiled {
    fn new(script: &Script) -> Result<Self, ScriptError> {
        let linked = &script.code;
        let mut why = Why::new();
        let (at, room) = why.room();
        let _guard = making();
        // SAFETY: the engine keeps nothing of what it is passed.
        let module = unsafe { ffi::dotlottie_walrus_load(linked.as_ptr(), linked.len(), at, room) };
        if module.is_null() {
            return Err(ScriptError::Compile(why.said()));
        }

        Ok(Self {
            module,
            has_jobs: script.jobs.is_some(),
        })
    }
}

impl Drop for Compiled {
    fn drop(&mut self) {
        let _guard = making();
        // SAFETY: what has an instance of it has this, and lets go of that first.
        unsafe { ffi::dotlottie_walrus_unload(self.module) };
    }
}

/// An instance, and what it calls the player as.
struct Instance {
    at: *mut ffi::dotlottie_walrus_instance,
    /// Bytes of the thread's stack that its functions have.
    stack: usize,
    /// In a box, as the engine names it.
    _owner: Box<Owner>,
    /// After the instance is freed.
    _compiled: Arc<Compiled>,
}

impl Instance {
    fn new(compiled: &Arc<Compiled>, owner: Owner) -> Result<Self, ScriptError> {
        let stack = if compiled.has_jobs {
            MAX_STACK / 2
        } else {
            MAX_STACK
        };
        let owner = Box::new(owner);
        let mut why = Why::new();
        let (at, room) = why.room();
        let _guard = making();
        // SAFETY: the module and the owner live as long as the instance.
        let made = unsafe {
            let owner = (&raw const *owner).cast::<c_void>();
            ffi::dotlottie_walrus_instantiate(compiled.module, owner, at, room)
        };
        if made.is_null() {
            return Err(ScriptError::Compile(why.said()));
        }

        Ok(Self {
            at: made,
            stack,
            _owner: owner,
            _compiled: Arc::clone(compiled),
        })
    }

    /// The function it exports as `name`.
    fn find(&self, name: &str) -> Option<Function> {
        let name = CString::new(name).ok()?;
        // SAFETY: the instance is there.
        let at = unsafe { ffi::dotlottie_walrus_find(self.at, name.as_ptr()) };
        let stack = self.stack;

        (!at.is_null()).then_some(Function { at, stack })
    }

    /// Where a global of 32 bits is that it exports, or null.
    fn global<T>(&self, name: &str) -> *mut T {
        let name = CString::new(name).unwrap_or_default();
        // SAFETY: as above.
        unsafe { ffi::dotlottie_walrus_global(self.at, name.as_ptr()) }.cast()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _guard = making();
        // SAFETY: nothing uses it after.
        unsafe { ffi::dotlottie_walrus_free(self.at) };
    }
}

/// A function of an instance, which is to be there when it is called.
#[derive(Clone, Copy)]
struct Function {
    at: *mut ffi::dotlottie_walrus_function,
    /// Bytes of the thread's stack that it has.
    stack: usize,
}

impl Function {
    /// Calls it. What it answers, if it does, is then the first of `args`. If it fails, why.
    ///
    /// # Safety
    /// Its instance is there, and is not running but for what waits for this.
    unsafe fn call(self, args: &mut [u32]) -> Result<(), String> {
        let mut why = Why::new();
        let (at, room) = why.room();
        let (args, count) = (args.as_mut_ptr(), args.len());
        let ran = ffi::dotlottie_walrus_call(self.at, args, count, self.stack, at, room);

        ran.then_some(()).ok_or_else(|| why.said())
    }
}

/// The memory of an instance.
///
/// # Safety
///
/// The instance is alive, and neither runs nor has its memory borrowed while
/// the answer is used.
unsafe fn memory<'a>(instance: *const ffi::dotlottie_walrus_instance) -> Option<&'a mut [u8]> {
    let mut len = 0;
    let base = ffi::dotlottie_walrus_memory(instance, &mut len);

    (!base.is_null()).then(|| std::slice::from_raw_parts_mut(base, len))
}

/// What an instance for another thread is made of: the module, and the instance whose
/// memory it is to have, which outlives all that are made of it.
#[derive(Clone)]
pub(crate) struct Seed {
    compiled: Arc<Compiled>,
    main: *const ffi::dotlottie_walrus_instance,
}

// SAFETY: a thread makes instances of the module, one at a time, and reads where the
// other has its memory while that waits for it.
unsafe impl Send for Seed {}

/// All that can change, as the engine has them.
pub(crate) type Globals = Vec<u8>;

/// The engine needs nothing of a thread.
pub(crate) struct ThreadEnv(());

impl ThreadEnv {
    pub(crate) fn new() -> Option<Self> {
        Some(Self(()))
    }
}

/// An instance that runs jobs.
pub(crate) struct Lane {
    fuel: *mut i32,
    index: u32,
    instance: Instance,
    job: Function,
    main: *const ffi::dotlottie_walrus_instance,
    stack: *mut u32,
}

// SAFETY: one thread at a time uses it.
unsafe impl Send for Lane {}

impl Lane {
    fn new(seed: &Seed, index: u32) -> Result<Self, ScriptError> {
        let instance = Instance::new(&seed.compiled, Owner::Job)?;
        let fuel = instance.global::<i32>(FUEL);
        let job = instance.find(JOB).filter(|_| !fuel.is_null());

        Ok(Self {
            fuel,
            index,
            job: job.ok_or(ScriptError::MissingExport(JOB))?,
            main: seed.main,
            stack: instance.global(STACK_POINTER),
            instance,
        })
    }

    /// Runs one job, and answers what is left of `fuel`.
    fn job(&mut self, round: &Round, nth: u32, fuel: i32) -> Result<i32, ScriptError> {
        // SAFETY: what is written are globals of this instance, which does not run, and as
        // many bytes as another instance of its module has. The other waits for this, and its
        // memory stays where it is meanwhile.
        unsafe {
            ffi::dotlottie_walrus_lend(self.instance.at, self.main);
            if ffi::dotlottie_walrus_globals(self.instance.at) == round.globals.len() {
                ffi::dotlottie_walrus_put_back(self.instance.at, round.globals.as_ptr());
            }
            let top = stack_top(round.stacks, self.index);
            if !self.stack.is_null() {
                *self.stack = top;
            }
            *self.fuel = fuel;
            let Err(why) = self.job.call(&mut [nth]) else {
                return Ok(*self.fuel);
            };
            if *self.fuel < 0 {
                return Err(ScriptError::OutOfFuel);
            }
            let overflow = self.stack.as_ref().and_then(|at| stack_overflow(*at, top));

            Err(overflow.unwrap_or(ScriptError::Trap(why)))
        }
    }
}

/// What the workers of a script are made of.
#[derive(Clone)]
pub(crate) struct Program(Arc<Compiled>);

/// What the instance of a worker has besides.
struct Apart {
    answers: Arc<Answers>,
    /// The instance. Null until it is made, which runs none of it.
    instance: Cell<*mut ffi::dotlottie_walrus_instance>,
    refused: Cell<Option<Refused>>,
}

/// An instance that is a worker.
pub(crate) struct WorkerVm {
    fuel: *const i32,
    instance: Instance,
    /// In a box, as the instance names it.
    apart: Box<Apart>,
}

// SAFETY: one thread at a time uses it, and what it has is its own or the engine's.
unsafe impl Send for WorkerVm {}

impl WorkerVm {
    /// Makes one, and runs what the script's language does as it starts.
    fn new(program: &Program, answers: Arc<Answers>) -> Result<Self, ScriptError> {
        let apart = Box::new(Apart {
            answers,
            instance: Cell::new(ptr::null_mut()),
            refused: Cell::new(None),
        });
        let instance = Instance::new(&program.0, Owner::Worker(&raw const *apart))?;
        apart.instance.set(instance.at);
        let mut vm = Self {
            fuel: instance.global(FUEL),
            instance,
            apart,
        };
        if vm.fuel.is_null() {
            return Err(ScriptError::MissingExport(FUEL));
        }
        for name in [START, INITIALIZE] {
            if vm.instance.find(name).is_some() {
                vm.run(name, [], START_FUEL)?;
            }
        }

        Ok(vm)
    }

    /// Has it answer a message.
    fn message(&mut self, message: &[u8]) -> Result<(), ScriptError> {
        let len = message.len() as u32;
        let at = self.run(ROOM, [0, 0, 1, len], MESSAGE_FUEL)?;
        // SAFETY: the instance does not run.
        unsafe { memory(self.instance.at) }
            .and_then(|memory| memory.get_mut(mailbox::SIZE as usize..))
            .and_then(|own| own.get_mut(at as usize..)?.get_mut(..message.len()))
            .ok_or(ScriptError::Refused(OUTSIDE))?
            .copy_from_slice(message);

        self.run(MESSAGE, [at, len], MESSAGE_FUEL).map(drop)
    }

    /// Runs what is exported as `name`, with at most `fuel`. Answers what it did, or what it
    /// was passed first.
    fn run<const N: usize>(
        &mut self,
        name: &'static str,
        mut args: [u32; N],
        fuel: i32,
    ) -> Result<u32, ScriptError> {
        let find = |name| {
            let found = self.instance.find(name);
            found.ok_or(ScriptError::MissingExport(name))
        };
        let (refuel, function) = (find(REFUEL)?, find(name)?);
        // SAFETY: the functions are of this instance, which does not run.
        let ran = unsafe {
            refuel
                .call(&mut [fuel as u32])
                .and_then(|()| function.call(&mut args))
        };
        if let Some(why) = self.apart.refused.take() {
            return Err(ScriptError::Refused(why));
        }
        if let Err(why) = ran {
            // SAFETY: the instance is there, and so is the counter in it.
            return Err(if unsafe { *self.fuel } < 0 {
                ScriptError::OutOfFuel
            } else {
                ScriptError::Trap(format!("in a worker, {why}"))
            });
        }
        // SAFETY: the instance does not run.
        let memory = unsafe { memory(self.instance.at) }.ok_or(ScriptError::Refused(OUTSIDE))?;
        workers::is_apart(memory).map_err(ScriptError::Refused)?;

        Ok(args.first().copied().unwrap_or_default())
    }
}

/// What a script calls to have its tape done. Null, or why the script is to stop.
///
/// # Safety
/// `owner` is what the instance that calls this was made with.
#[no_mangle]
unsafe extern "C" fn dotlottie_walrus_flush(
    owner: *const c_void,
    answer: *mut i32,
) -> *const c_char {
    const REFUSED: *const c_char = c"refused".as_ptr();

    match &*owner.cast::<Owner>() {
        Owner::Job => c"a job called the player".as_ptr(),
        Owner::Worker(apart) => {
            // SAFETY: the worker that runs has it.
            let apart = &**apart;
            let heard = memory(apart.instance.get()).ok_or(OUTSIDE);
            match heard.and_then(|memory| apart.answers.hear(memory)) {
                Ok(()) => ptr::null(),
                Err(why) => {
                    apart.refused.set(Some(why));
                    REFUSED
                }
            }
        }
        Owner::Script(shared) => {
            // SAFETY: the `Vm` that runs the script has it.
            let shared = &**shared;
            let done = memory(shared.instance.get())
                .ok_or(OUTSIDE)
                .and_then(|memory| drain(&mut shared.host.borrow_mut(), memory))
                .and_then(|done| {
                    if done.jobs > 0 {
                        run_jobs(shared, done.jobs)?;
                    }
                    Ok(done.number)
                });
            match done {
                Ok(number) => {
                    *answer = number as i32;
                    ptr::null()
                }
                Err(why) => {
                    shared.refused.set(Some(why));
                    REFUSED
                }
            }
        }
    }
}

/// # Safety
/// The script waits for this.
unsafe fn run_jobs(shared: &Shared, count: u32) -> Result<(), Refused> {
    let instance = shared.instance.get();
    let mut lanes = shared.lanes.borrow_mut();
    let lanes = lanes.as_mut().ok_or("jobs, and has none")?;
    if !lanes.has_stacks() {
        // What the script has of memory is below, so nothing of it is there.
        let pages = memory(instance).ok_or(OUTSIDE)?.len() as u32 >> 16;
        if !ffi::dotlottie_walrus_grow(instance, MAX_LANES * STACK_PAGES) {
            return Err(NO_STACKS);
        }
        lanes.place((pages << 16) - mailbox::SIZE);
    }
    let fuel = shared.fuel.get();
    // SAFETY: no job runs, here and below. The script grows no memory from one.
    let left = close(memory(instance).ok_or(OUTSIDE)?);
    let ran = lanes.run(count, *fuel, |kept| {
        kept.resize(ffi::dotlottie_walrus_globals(instance), 0);
        ffi::dotlottie_walrus_keep(instance, kept.as_mut_ptr());
    });
    open(memory(instance).ok_or(OUTSIDE)?, left);
    *fuel = *ran.as_ref().unwrap_or(&-1);
    let is_whole = ran.is_ok();
    shared.stopped.set(ran.err());

    is_whole.then_some(()).ok_or("jobs that did not end")
}

pub(crate) struct Vm {
    fuel: *const i32,
    refuel: Function,
    update: Function,
    instance: Instance,
    shared: Rc<Shared>,
}

impl Vm {
    /// Compiles and instantiates a linked module. None of it has run.
    pub(crate) fn new(script: &Script, host: Host) -> Result<Self, ScriptError> {
        let compiled = Arc::new(Compiled::new(script)?);
        let mut host = host;
        if script.has_workers {
            host.workers.have(Program(Arc::clone(&compiled)));
        }
        let shared = Rc::new(Shared {
            host: RefCell::new(host),
            instance: Cell::new(ptr::null_mut()),
            refused: Cell::new(None),
            fuel: Cell::new(ptr::null_mut()),
            lanes: RefCell::new(None),
            stopped: Cell::new(None),
        });
        let instance = Instance::new(&compiled, Owner::Script(Rc::as_ptr(&shared)))?;
        shared.instance.set(instance.at);
        let fuel = instance.global::<i32>(FUEL);
        if fuel.is_null() {
            return Err(ScriptError::MissingExport(FUEL));
        }
        shared.fuel.set(fuel);
        let find = |name| {
            let found = instance.find(name);
            found.ok_or(ScriptError::MissingExport(name))
        };
        let (refuel, update) = (find(REFUEL)?, find(UPDATE)?);
        if script.jobs.is_some() {
            let main = instance.at;
            *shared.lanes.borrow_mut() = Some(Lanes::new(Seed { compiled, main })?);
        }

        Ok(Self {
            fuel,
            refuel,
            update,
            instance,
            shared,
        })
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.shared.host.borrow_mut())
    }

    /// Whether the script was compiled, and is not interpreted.
    #[cfg(feature = "script-bench")]
    pub(crate) fn is_compiled(&self) -> bool {
        // SAFETY: the module is there.
        unsafe { ffi::dotlottie_walrus_is_compiled(self.instance._compiled.module) }
    }

    /// The number at an address of the script's.
    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (mailbox::SIZE + at) as usize;
        // SAFETY: the script does not run.
        let memory = unsafe { memory(self.instance.at) }.unwrap();
        u32::from_le_bytes(memory[at..at + 4].try_into().unwrap())
    }

    /// Does what is on the tape.
    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        // SAFETY: the script does not run.
        let memory = unsafe { memory(self.instance.at) }.ok_or(ScriptError::Refused(OUTSIDE))?;
        drain(&mut self.shared.host.borrow_mut(), memory)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    /// Puts `words` at `at` of the mailbox.
    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        // SAFETY: the script does not run.
        unsafe { memory(self.instance.at) }
            .ok_or(OUTSIDE)
            .and_then(|memory| tell(memory, at, words))
            .map_err(ScriptError::Refused)
    }

    /// Runs what is exported as `name`, if anything is, with at most `fuel`,
    /// and does what it asked for.
    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        let Some(function) = self.instance.find(name) else {
            return Ok(());
        };
        // SAFETY: the functions are of this instance, which does not run.
        let ran = unsafe {
            let ran = self.refuel.call(&mut [fuel as u32]);
            ran.and_then(|()| match *args {
                [] => function.call(&mut []),
                [width, height] => function.call(&mut [width.to_bits(), height.to_bits()]),
                _ => unreachable!("no hook takes as many"),
            })
        };

        self.finish(ran)
    }

    /// Runs a frame.
    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        // SAFETY: as above.
        let ran = unsafe { self.update.call(&mut [delta.to_bits(), fuel as u32]) };

        self.finish(ran)
    }

    fn finish(&mut self, ran: Result<(), String>) -> Result<(), ScriptError> {
        let Err(why) = ran else {
            return self.drain();
        };
        if let Some(why) = self.shared.stopped.take() {
            return Err(why);
        }
        if let Some(why) = self.shared.refused.take() {
            return Err(ScriptError::Refused(why));
        }

        // SAFETY: the instance is there, and so is the counter in it.
        Err(if unsafe { *self.fuel } < 0 {
            ScriptError::OutOfFuel
        } else {
            ScriptError::Trap(why)
        })
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        // Their threads end with them, and with those the use of the instance.
        self.shared.lanes.take();
    }
}
