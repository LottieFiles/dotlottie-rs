//! A linked script on WAMR's interpreter, as `deps/wamr/` has it. It reads what
//! the linker writes for a call as one instruction, so a change to one is a
//! change to both.

use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr, CString},
    ptr,
    rc::Rc,
    sync::{Mutex, OnceLock, PoisonError},
};

use crate::scene::Refused;
use crate::script::{
    host::{close, drain, open, tell, Host, NO_STACKS, OUTSIDE},
    link::{
        stack_overflow, stack_top, Script, Sharing, FLUSH, FUEL, JOB, MAX_LANES, REFUEL,
        STACK as STACK_POINTER, STACK_PAGES, UPDATE,
    },
    mailbox, ScriptError,
};

#[path = "lanes.rs"]
mod lanes;

use lanes::{Lanes, Round};

#[allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]
#[allow(clippy::all)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/wamr.rs"));
}

/// Whether the linker is to check that each access is in the memory: the engine
/// does.
pub(crate) const CHECKS_ACCESS: bool = false;
/// Bytes of the stack a script's calls have.
const STACK: u32 = 1 << 20;

/// What a thread's stack is that only runs jobs.
const JOB_STACK: u32 = 1 << 18;

pub(crate) fn sharing() -> Sharing {
    Sharing::Lent
}

extern "C" {
    fn dotlottie_lend_memory(to: ffi::wasm_module_inst_t, from: ffi::wasm_module_inst_t);
    fn dotlottie_globals(instance: ffi::wasm_module_inst_t, size: *mut u32) -> *mut u8;
}

struct Shared {
    host: RefCell<Host>,
    /// Why a call of the script was refused.
    refused: Cell<Option<Refused>>,
    fuel: Cell<*mut i32>,
    /// `None` if it has no jobs.
    lanes: RefCell<Option<Lanes>>,
    /// What stopped a job.
    stopped: Cell<Option<ScriptError>>,
}

/// What an instance for another thread is made of: the module, and the instance whose
/// memory it is to have. Both outlive all that are made of it.
#[derive(Clone)]
pub(crate) struct Seed {
    module: ffi::wasm_module_t,
    main: ffi::wasm_module_inst_t,
}

// SAFETY: a thread makes instances of the module, one at a time, and reads where the
// other has its memory.
unsafe impl Send for Seed {}

/// All of them, as the engine has them.
pub(crate) type Globals = Vec<u8>;

/// What the engine needs of a thread that runs jobs, for as long as it does.
pub(crate) struct ThreadEnv(());

impl ThreadEnv {
    pub(crate) fn new() -> Option<Self> {
        // SAFETY: the engine was started, and this thread has none.
        unsafe { ffi::wasm_runtime_init_thread_env() }.then_some(Self(()))
    }
}

impl Drop for ThreadEnv {
    fn drop(&mut self) {
        // SAFETY: it was made on this thread, which keeps it.
        unsafe { ffi::wasm_runtime_destroy_thread_env() };
    }
}

/// An instance that runs jobs. What is null was not made yet.
pub(crate) struct Lane {
    env: ffi::wasm_exec_env_t,
    fuel: *mut i32,
    index: u32,
    instance: ffi::wasm_module_inst_t,
    job: ffi::wasm_function_inst_t,
    stack: *mut u32,
}

// SAFETY: one thread at a time uses it.
unsafe impl Send for Lane {}

/// Where a global of an instance is that is exported, or null.
///
/// # Safety
/// The instance is alive.
unsafe fn global<T>(instance: ffi::wasm_module_inst_t, name: &str) -> *mut T {
    let mut found = std::mem::zeroed::<ffi::wasm_global_inst_t>();
    let name = CString::new(name).unwrap_or_default();
    if ffi::wasm_runtime_get_export_global_inst(instance, name.as_ptr(), &mut found) {
        found.global_data.cast()
    } else {
        ptr::null_mut()
    }
}

/// What stopped what an instance ran, in the engine's words.
///
/// # Safety
/// The instance is alive, and does not run.
unsafe fn exception(instance: ffi::wasm_module_inst_t) -> String {
    let why = ffi::wasm_runtime_get_exception(instance);
    let said = (!why.is_null()).then(|| CStr::from_ptr(why).to_string_lossy().into_owned());
    ffi::wasm_runtime_clear_exception(instance);

    let said = said.unwrap_or_default();
    said.trim_start_matches("Exception: ").into()
}

impl Lane {
    fn new(seed: &Seed, index: u32) -> Result<Self, ScriptError> {
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

        let mut lane = Self {
            env: ptr::null_mut(),
            fuel: ptr::null_mut(),
            index,
            instance: ptr::null_mut(),
            job: ptr::null_mut(),
            stack: ptr::null_mut(),
        };
        let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the module and the other instance are alive, and what is found in this
        // one lives as long as it.
        unsafe {
            lane.instance = made(|why, room| {
                ffi::wasm_runtime_instantiate(seed.module, JOB_STACK, 0, why, room)
            })?;
            dotlottie_lend_memory(lane.instance, seed.main);
            lane.env = ffi::wasm_runtime_create_exec_env(lane.instance, JOB_STACK);
            if lane.env.is_null() {
                return Err(ScriptError::Compile("no memory for its stack".into()));
            }
            lane.fuel = global(lane.instance, FUEL);
            lane.stack = global(lane.instance, STACK_POINTER);
            let name = CString::new(JOB).unwrap_or_default();
            lane.job = ffi::wasm_runtime_lookup_function(lane.instance, name.as_ptr());
        }
        if lane.fuel.is_null() || lane.job.is_null() {
            return Err(ScriptError::MissingExport(JOB));
        }

        Ok(lane)
    }

    /// Runs one job, and answers what is left of `fuel`.
    fn job(&mut self, round: &Round, nth: u32, fuel: i32) -> Result<i32, ScriptError> {
        // SAFETY: what is written are globals of this instance, which does not run, and as
        // many bytes as another instance of its module has.
        unsafe {
            let mut size = 0;
            let globals = dotlottie_globals(self.instance, &mut size);
            if size as usize == round.globals.len() {
                ptr::copy_nonoverlapping(round.globals.as_ptr(), globals, round.globals.len());
            }
            let top = stack_top(round.stacks, self.index);
            if !self.stack.is_null() {
                *self.stack = top;
            }
            *self.fuel = fuel;
            let mut args = [nth];
            let ran = ffi::wasm_runtime_call_wasm(self.env, self.job, 1, args.as_mut_ptr());
            if ran {
                return Ok(*self.fuel);
            }
            let why = exception(self.instance);
            if *self.fuel < 0 {
                return Err(ScriptError::OutOfFuel);
            }
            let overflow = self.stack.as_ref().and_then(|at| stack_overflow(*at, top));

            Err(overflow.unwrap_or(ScriptError::Trap(why)))
        }
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        // SAFETY: each is this one's own but for the memory, which is given back first.
        unsafe {
            if !self.env.is_null() {
                ffi::wasm_runtime_destroy_exec_env(self.env);
            }
            if !self.instance.is_null() {
                dotlottie_lend_memory(self.instance, ptr::null_mut());
                ffi::wasm_runtime_deinstantiate(self.instance);
            }
        }
    }
}

/// What is null was not made yet.
pub(crate) struct Vm {
    env: ffi::wasm_exec_env_t,
    fuel: *const i32,
    instance: ffi::wasm_module_inst_t,
    module: ffi::wasm_module_t,
    refuel: ffi::wasm_function_inst_t,
    shared: Rc<Shared>,
    update: ffi::wasm_function_inst_t,
    /// The engine changes the module it is given, and keeps pointers into it.
    _linked: Vec<u8>,
}

/// Starts the engine, once for the process. It is never stopped.
fn start() -> bool {
    static IS_STARTED: OnceLock<bool> = OnceLock::new();

    *IS_STARTED.get_or_init(|| {
        let [module, name] = [FLUSH.0, FLUSH.1].map(|name| CString::new(name).unwrap().into_raw());
        // The engine sorts them where they are, and keeps them.
        let natives = Box::leak(Box::new([ffi::NativeSymbol {
            symbol: name,
            func_ptr: flush as *mut c_void,
            signature: c"()i".as_ptr(),
            attachment: ptr::null_mut(),
        }]));
        // SAFETY: what is passed is never freed, and `flush` is of the type its
        // signature says.
        unsafe {
            ffi::wasm_runtime_init()
                && ffi::wasm_runtime_register_natives(module, natives.as_mut_ptr(), 1)
        }
    })
}

/// The memory of an instance.
///
/// # Safety
///
/// The instance is alive, and neither runs nor has its memory borrowed while
/// the answer is used.
unsafe fn memory<'a>(instance: ffi::wasm_module_inst_t) -> Option<&'a mut [u8]> {
    let memory = ffi::wasm_runtime_get_default_memory(instance);
    if memory.is_null() {
        return None;
    }
    // One that never grows is a single page, as large as it is.
    let len =
        ffi::wasm_memory_get_cur_page_count(memory) * ffi::wasm_memory_get_bytes_per_page(memory);
    let base = ffi::wasm_memory_get_base_address(memory).cast::<u8>();

    (!base.is_null()).then(|| std::slice::from_raw_parts_mut(base, len as usize))
}

/// What a script calls to have its tape done.
unsafe extern "C" fn flush(env: ffi::wasm_exec_env_t) -> i32 {
    let instance = ffi::wasm_runtime_get_module_inst(env);
    let shared = ffi::wasm_runtime_get_custom_data(instance).cast::<Shared>();
    if shared.is_null() {
        let why = c"a job called the player";
        ffi::wasm_runtime_set_exception(instance, why.as_ptr());
        return 0;
    }
    // SAFETY: `Vm::new` put it there, and the `Vm` that runs the script has it.
    let shared = &*shared;
    let done = memory(instance)
        .ok_or(OUTSIDE)
        .and_then(|memory| drain(&mut shared.host.borrow_mut(), memory))
        .and_then(|answer| {
            if answer.jobs > 0 {
                run_jobs(instance, shared, answer.jobs)?;
            }
            Ok(answer.number)
        });

    match done {
        Ok(answer) => answer as i32,
        Err(why) => {
            shared.refused.set(Some(why));
            ffi::wasm_runtime_set_exception(instance, c"refused".as_ptr());
            0
        }
    }
}

/// # Safety
/// The instance is what `shared` is of, and waits for this.
unsafe fn run_jobs(
    instance: ffi::wasm_module_inst_t,
    shared: &Shared,
    count: u32,
) -> Result<(), Refused> {
    let mut lanes = shared.lanes.borrow_mut();
    let lanes = lanes.as_mut().ok_or("jobs, and has none")?;
    if !lanes.has_stacks() {
        // What the script has of memory is below, so nothing of it is there.
        let pages = memory(instance).ok_or(OUTSIDE)?.len() as u32 >> 16;
        if !ffi::wasm_runtime_enlarge_memory(instance, u64::from(MAX_LANES * STACK_PAGES)) {
            return Err(NO_STACKS);
        }
        lanes.place((pages << 16) - mailbox::SIZE);
    }
    let fuel = shared.fuel.get();
    // SAFETY: no job runs, here and below. The script grows no memory from one.
    let left = close(memory(instance).ok_or(OUTSIDE)?);
    let ran = lanes.run(count, *fuel, |kept| {
        let mut size = 0;
        let globals = dotlottie_globals(instance, &mut size);
        kept.clear();
        kept.extend_from_slice(std::slice::from_raw_parts(globals, size as usize));
    });
    open(memory(instance).ok_or(OUTSIDE)?, left);
    *fuel = *ran.as_ref().unwrap_or(&-1);
    let is_whole = ran.is_ok();
    shared.stopped.set(ran.err());

    is_whole.then_some(()).ok_or("jobs that did not end")
}

/// What `make` made, or what the engine says of why it did not.
fn made<T>(make: impl FnOnce(*mut c_char, u32) -> *mut T) -> Result<*mut T, ScriptError> {
    let mut why = [0; 128];
    let made = make(why.as_mut_ptr(), why.len() as u32);
    if !made.is_null() {
        return Ok(made);
    }
    // SAFETY: the engine ends what it writes there, and it is zeros otherwise.
    let why = unsafe { CStr::from_ptr(why.as_ptr()) };

    Err(ScriptError::Compile(why.to_string_lossy().into_owned()))
}

impl Vm {
    /// Compiles and instantiates a linked module. None of it has run.
    pub(crate) fn new(script: &Script, host: Host) -> Result<Self, ScriptError> {
        if !start() {
            return Err(ScriptError::Compile("the engine did not start".into()));
        }
        let mut linked = script.code.clone();
        let (code, len) = (linked.as_mut_ptr(), linked.len() as u32);
        // What it has by the time something fails is freed as it is dropped.
        let mut vm = Self {
            env: ptr::null_mut(),
            fuel: ptr::null(),
            instance: ptr::null_mut(),
            module: ptr::null_mut(),
            refuel: ptr::null_mut(),
            shared: Rc::new(Shared {
                host: RefCell::new(host),
                refused: Cell::new(None),
                fuel: Cell::new(ptr::null_mut()),
                lanes: RefCell::new(None),
                stopped: Cell::new(None),
            }),
            update: ptr::null_mut(),
            _linked: linked,
        };
        // SAFETY: the bytes live as long as the module, that as long as the
        // instance, and that as long as what is found in it.
        unsafe {
            vm.module = made(|why, room| ffi::wasm_runtime_load(code, len, why, room))?;
            vm.instance =
                made(|why, room| ffi::wasm_runtime_instantiate(vm.module, STACK, 0, why, room))?;
            let shared = Rc::as_ptr(&vm.shared).cast_mut().cast();
            ffi::wasm_runtime_set_custom_data(vm.instance, shared);
            vm.env = ffi::wasm_runtime_create_exec_env(vm.instance, STACK);
            if vm.env.is_null() {
                return Err(ScriptError::Compile("no memory for its stack".into()));
            }

            let fuel = global::<i32>(vm.instance, FUEL);
            if fuel.is_null() {
                return Err(ScriptError::MissingExport(FUEL));
            }
            vm.fuel = fuel;
            vm.shared.fuel.set(fuel);
            if script.jobs.is_some() {
                let seed = Seed {
                    module: vm.module,
                    main: vm.instance,
                };
                *vm.shared.lanes.borrow_mut() = Some(Lanes::new(seed)?);
            }
        }
        vm.refuel = vm.find(REFUEL).ok_or(ScriptError::MissingExport(REFUEL))?;
        vm.update = vm.find(UPDATE).ok_or(ScriptError::MissingExport(UPDATE))?;

        Ok(vm)
    }

    fn find(&self, name: &str) -> Option<ffi::wasm_function_inst_t> {
        let name = CString::new(name).ok()?;
        // SAFETY: the instance is alive.
        let found = unsafe { ffi::wasm_runtime_lookup_function(self.instance, name.as_ptr()) };

        (!found.is_null()).then_some(found)
    }

    /// Calls what answers nothing. Whether it ran to its end.
    fn call<const N: usize>(
        &mut self,
        function: ffi::wasm_function_inst_t,
        mut args: [u32; N],
    ) -> bool {
        // SAFETY: the function is one of this instance's. The engine checks how
        // many arguments it takes.
        unsafe { ffi::wasm_runtime_call_wasm(self.env, function, N as u32, args.as_mut_ptr()) }
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.shared.host.borrow_mut())
    }

    /// The number at an address of the script's.
    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (crate::script::mailbox::SIZE + at) as usize;
        // SAFETY: the script does not run.
        let memory = unsafe { memory(self.instance) }.unwrap();
        u32::from_le_bytes(memory[at..at + 4].try_into().unwrap())
    }

    /// Does what is on the tape.
    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        // SAFETY: the script does not run.
        let memory = unsafe { memory(self.instance) }.ok_or(ScriptError::Refused(OUTSIDE))?;
        drain(&mut self.shared.host.borrow_mut(), memory)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    /// Puts `words` at `at` of the mailbox.
    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        // SAFETY: the script does not run.
        unsafe { memory(self.instance) }
            .ok_or(OUTSIDE)
            .and_then(|memory| tell(memory, at, words))
            .map_err(ScriptError::Refused)
    }

    /// Runs what is exported as `name`, if anything is, with at most `fuel`,
    /// and does what it asked for.
    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        let Some(function) = self.find(name) else {
            return Ok(());
        };
        let ran = self.call(self.refuel, [fuel as u32])
            && match *args {
                [] => self.call(function, []),
                [width, height] => self.call(function, [width.to_bits(), height.to_bits()]),
                _ => unreachable!("no hook takes as many"),
            };

        self.finish(ran)
    }

    /// Runs a frame.
    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        let ran = self.call(self.update, [delta.to_bits(), fuel as u32]);

        self.finish(ran)
    }

    fn finish(&mut self, ran: bool) -> Result<(), ScriptError> {
        if ran {
            return self.drain();
        }
        // SAFETY: the instance is alive, and so is the counter in it.
        let (why, left) = unsafe { (exception(self.instance), *self.fuel) };
        if let Some(why) = self.shared.stopped.take() {
            return Err(why);
        }
        if let Some(why) = self.shared.refused.take() {
            return Err(ScriptError::Refused(why));
        }

        Err(if left < 0 {
            ScriptError::OutOfFuel
        } else {
            ScriptError::Trap(why)
        })
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        // Their threads end with them, and with those the use of all below.
        self.shared.lanes.take();
        // SAFETY: each is this one's own, and nothing uses it after. What uses
        // another is freed before that.
        unsafe {
            if !self.env.is_null() {
                ffi::wasm_runtime_destroy_exec_env(self.env);
            }
            if !self.instance.is_null() {
                ffi::wasm_runtime_deinstantiate(self.instance);
            }
            if !self.module.is_null() {
                ffi::wasm_runtime_unload(self.module);
            }
        }
    }
}

/// What the engine counts, for a test to hold it to.
#[cfg(all(script_wamr, feature = "script-bench"))]
pub(crate) mod counts {
    extern "C" {
        fn dotlottie_take_allocations() -> u32;
        #[cfg(test)]
        fn dotlottie_take_merged(which: u32) -> u32;
    }

    /// How often it allocated on this thread since this was last asked.
    pub(crate) fn allocations() -> u32 {
        // SAFETY: it reads a number of this thread's.
        unsafe { dotlottie_take_allocations() }
    }

    /// How much of what the linker wrote it read as one instruction, in the
    /// modules this thread loaded since this was last asked: takings from the
    /// counter, calls, and calls that take lists.
    #[cfg(test)]
    pub(crate) fn merged() -> [u32; 3] {
        // SAFETY: as above, and there are three.
        [0, 1, 2].map(|which| unsafe { dotlottie_take_merged(which) })
    }
}
