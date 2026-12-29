use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr, CString},
    ptr,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

use crate::scene::Refused;
use crate::script::{
    host::{close, drain, open, tell, Host, OUTSIDE},
    link::{
        stack_overflow, stack_top, stacks, Script, Sharing, FLUSH, FUEL, INITIALIZE, JOB, MESSAGE,
        REFUEL, ROOM, STACK as STACK_POINTER, START, UPDATE,
    },
    mailbox, ScriptError,
};

#[path = "lanes.rs"]
mod lanes;
#[path = "crew.rs"]
pub(crate) mod workers;

use lanes::{Lanes, Round};
use workers::Answers;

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

const STACK: u32 = 1 << 20;

const JOB_STACK: u32 = 1 << 18;

pub(crate) const fn sharing() -> Sharing {
    Sharing::Lent
}

extern "C" {
    fn dotlottie_lend_memory(to: ffi::wasm_module_inst_t, from: ffi::wasm_module_inst_t);
    fn dotlottie_globals(instance: ffi::wasm_module_inst_t, size: *mut u32) -> *mut u8;
}

struct Shared {
    host: RefCell<Host>,
    refused: Cell<Option<Refused>>,
    fuel: Cell<*mut i32>,
    lanes: RefCell<Option<Lanes>>,
    stopped: Cell<Option<ScriptError>>,
}

#[derive(Clone)]
pub(crate) struct Seed {
    module: ffi::wasm_module_t,
    main: ffi::wasm_module_inst_t,
}

unsafe impl Send for Seed {}

pub(crate) type Globals = Vec<u8>;

pub(crate) struct ThreadEnv(());

impl ThreadEnv {
    pub(crate) fn new() -> Option<Self> {
        unsafe { ffi::wasm_runtime_init_thread_env() }.then_some(Self(()))
    }
}

impl Drop for ThreadEnv {
    fn drop(&mut self) {
        unsafe { ffi::wasm_runtime_destroy_thread_env() };
    }
}

pub(crate) struct Lane {
    env: ffi::wasm_exec_env_t,
    fuel: *mut i32,
    index: u32,
    instance: ffi::wasm_module_inst_t,
    job: ffi::wasm_function_inst_t,
    stack: *mut u32,
}

unsafe impl Send for Lane {}

unsafe fn global<T>(instance: ffi::wasm_module_inst_t, name: &str) -> *mut T {
    let mut found = std::mem::zeroed::<ffi::wasm_global_inst_t>();
    let name = CString::new(name).unwrap_or_default();
    if ffi::wasm_runtime_get_export_global_inst(instance, name.as_ptr(), &mut found) {
        found.global_data.cast()
    } else {
        ptr::null_mut()
    }
}

unsafe fn exception(instance: ffi::wasm_module_inst_t) -> String {
    let why = ffi::wasm_runtime_get_exception(instance);
    let said = (!why.is_null()).then(|| CStr::from_ptr(why).to_string_lossy().into_owned());
    ffi::wasm_runtime_clear_exception(instance);

    let said = said.unwrap_or_default();
    said.trim_start_matches("Exception: ").into()
}

fn making() -> MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lane {
    fn new(seed: &Seed, index: u32) -> Result<Self, ScriptError> {
        let mut lane = Self {
            env: ptr::null_mut(),
            fuel: ptr::null_mut(),
            index,
            instance: ptr::null_mut(),
            job: ptr::null_mut(),
            stack: ptr::null_mut(),
        };
        let _guard = making();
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

    fn job(&mut self, round: &Round, nth: u32, fuel: i32) -> Result<i32, ScriptError> {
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

struct Compiled {
    module: ffi::wasm_module_t,
    _linked: Vec<u8>,
}

unsafe impl Send for Compiled {}
unsafe impl Sync for Compiled {}

impl Compiled {
    fn new(mut linked: Vec<u8>) -> Result<Self, ScriptError> {
        let (code, len) = (linked.as_mut_ptr(), linked.len() as u32);
        let module = made(|why, room| unsafe { ffi::wasm_runtime_load(code, len, why, room) })?;

        Ok(Self {
            module,
            _linked: linked,
        })
    }
}

impl Drop for Compiled {
    fn drop(&mut self) {
        unsafe { ffi::wasm_runtime_unload(self.module) };
    }
}

#[derive(Clone)]
pub(crate) struct Program(Arc<Compiled>);

struct Apart {
    answers: Arc<Answers>,
    refused: Cell<Option<Refused>>,
}

pub(crate) struct WorkerVm {
    apart: Box<Apart>,
    env: ffi::wasm_exec_env_t,
    fuel: *const i32,
    instance: ffi::wasm_module_inst_t,
    limit: i32,
    _program: Program,
}

unsafe impl Send for WorkerVm {}

impl WorkerVm {
    fn new(program: &Program, answers: Arc<Answers>, limit: i32) -> Result<Self, ScriptError> {
        let mut vm = Self {
            apart: Box::new(Apart {
                answers,
                refused: Cell::new(None),
            }),
            env: ptr::null_mut(),
            fuel: ptr::null(),
            instance: ptr::null_mut(),
            limit,
            _program: program.clone(),
        };
        let guard = making();
        unsafe {
            let module = program.0.module;
            vm.instance =
                made(|why, room| ffi::wasm_runtime_instantiate(module, STACK, 0, why, room))?;
            vm.env = ffi::wasm_runtime_create_exec_env(vm.instance, STACK);
            if vm.env.is_null() {
                return Err(ScriptError::Compile("no memory for its stack".into()));
            }
            ffi::wasm_runtime_set_user_data(vm.env, (&raw const *vm.apart).cast_mut().cast());
            vm.fuel = global(vm.instance, FUEL);
        }
        drop(guard);
        if vm.fuel.is_null() {
            return Err(ScriptError::MissingExport(FUEL));
        }
        for name in [START, INITIALIZE] {
            if find(vm.instance, name).is_some() {
                vm.run(name, [])?;
            }
        }

        Ok(vm)
    }

    fn message(&mut self, message: &[u8]) -> Result<(), ScriptError> {
        let len = message.len() as u32;
        let at = self.run(ROOM, [0, 0, 1, len])?;
        unsafe { memory(self.instance) }
            .and_then(|memory| memory.get_mut(mailbox::SIZE as usize..))
            .and_then(|own| own.get_mut(at as usize..)?.get_mut(..message.len()))
            .ok_or(ScriptError::Refused(OUTSIDE))?
            .copy_from_slice(message);

        self.run(MESSAGE, [at, len]).map(drop)
    }

    fn run<const N: usize>(
        &mut self,
        name: &'static str,
        mut args: [u32; N],
    ) -> Result<u32, ScriptError> {
        let refuel = find(self.instance, REFUEL).ok_or(ScriptError::MissingExport(REFUEL))?;
        let function = find(self.instance, name).ok_or(ScriptError::MissingExport(name))?;
        let ran = unsafe {
            let call = |function, args: &mut [u32]| {
                ffi::wasm_runtime_call_wasm(
                    self.env,
                    function,
                    args.len() as u32,
                    args.as_mut_ptr(),
                )
            };
            call(refuel, &mut [self.limit as u32]) && call(function, &mut args)
        };
        if let Some(why) = self.apart.refused.take() {
            return Err(ScriptError::Refused(why));
        }
        if !ran {
            let (why, left) = unsafe { (exception(self.instance), *self.fuel) };
            return Err(if left < 0 {
                ScriptError::OutOfFuel
            } else {
                ScriptError::Trap(format!("in a worker, {why}"))
            });
        }
        let memory = unsafe { memory(self.instance) }.ok_or(ScriptError::Refused(OUTSIDE))?;
        workers::is_apart(memory).map_err(ScriptError::Refused)?;

        Ok(args.first().copied().unwrap_or_default())
    }
}

impl Drop for WorkerVm {
    fn drop(&mut self) {
        unsafe {
            if !self.env.is_null() {
                ffi::wasm_runtime_destroy_exec_env(self.env);
            }
            if !self.instance.is_null() {
                ffi::wasm_runtime_deinstantiate(self.instance);
            }
        }
    }
}

fn find(instance: ffi::wasm_module_inst_t, name: &str) -> Option<ffi::wasm_function_inst_t> {
    let name = CString::new(name).ok()?;
    let found = unsafe { ffi::wasm_runtime_lookup_function(instance, name.as_ptr()) };

    (!found.is_null()).then_some(found)
}

pub(crate) struct Vm {
    env: ffi::wasm_exec_env_t,
    fuel: *const i32,
    instance: ffi::wasm_module_inst_t,
    refuel: ffi::wasm_function_inst_t,
    shared: Rc<Shared>,
    update: ffi::wasm_function_inst_t,
    _compiled: Arc<Compiled>,
}

fn start() -> bool {
    static IS_STARTED: OnceLock<bool> = OnceLock::new();

    *IS_STARTED.get_or_init(|| {
        let [module, name] = [FLUSH.0, FLUSH.1].map(|name| CString::new(name).unwrap().into_raw());
        let natives = Box::leak(Box::new([ffi::NativeSymbol {
            symbol: name,
            func_ptr: flush as *mut c_void,
            signature: c"()i".as_ptr(),
            attachment: ptr::null_mut(),
        }]));
        unsafe {
            ffi::wasm_runtime_init()
                && ffi::wasm_runtime_register_natives(module, natives.as_mut_ptr(), 1)
        }
    })
}

unsafe fn memory<'a>(instance: ffi::wasm_module_inst_t) -> Option<&'a mut [u8]> {
    let memory = ffi::wasm_runtime_get_default_memory(instance);
    if memory.is_null() {
        return None;
    }
    let len =
        ffi::wasm_memory_get_cur_page_count(memory) * ffi::wasm_memory_get_bytes_per_page(memory);
    let base = ffi::wasm_memory_get_base_address(memory).cast::<u8>();

    (!base.is_null()).then(|| std::slice::from_raw_parts_mut(base, len as usize))
}

unsafe extern "C" fn flush(env: ffi::wasm_exec_env_t) -> i32 {
    let instance = ffi::wasm_runtime_get_module_inst(env);
    let shared = ffi::wasm_runtime_get_custom_data(instance).cast::<Shared>();
    if shared.is_null() {
        if let Some(apart) = ffi::wasm_runtime_get_user_data(env)
            .cast::<Apart>()
            .as_ref()
        {
            let heard = memory(instance).ok_or(OUTSIDE);
            if let Err(why) = heard.and_then(|memory| apart.answers.hear(memory)) {
                apart.refused.set(Some(why));
                ffi::wasm_runtime_set_exception(instance, c"refused".as_ptr());
            }
            return 0;
        }
        let why = c"a job called the player";
        ffi::wasm_runtime_set_exception(instance, why.as_ptr());
        return 0;
    }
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

unsafe fn run_jobs(
    instance: ffi::wasm_module_inst_t,
    shared: &Shared,
    count: u32,
) -> Result<(), Refused> {
    let mut lanes = shared.lanes.borrow_mut();
    let lanes = lanes.as_mut().ok_or("jobs, and has none")?;
    lanes.place(stacks(memory(instance).ok_or(OUTSIDE)?.len()));
    let fuel = shared.fuel.get();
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

fn made<T>(make: impl FnOnce(*mut c_char, u32) -> *mut T) -> Result<*mut T, ScriptError> {
    let mut why = [0; 128];
    let made = make(why.as_mut_ptr(), why.len() as u32);
    if !made.is_null() {
        return Ok(made);
    }
    let why = unsafe { CStr::from_ptr(why.as_ptr()) };

    Err(ScriptError::Compile(why.to_string_lossy().into_owned()))
}

impl Vm {
    pub(crate) fn new(script: &Script, host: Host) -> Result<Self, ScriptError> {
        if !start() {
            return Err(ScriptError::Compile("the engine did not start".into()));
        }
        let compiled = Arc::new(Compiled::new(script.code.clone())?);
        let mut host = host;
        if script.has_workers {
            host.workers.have(Program(Arc::clone(&compiled)));
        }
        let mut vm = Self {
            env: ptr::null_mut(),
            fuel: ptr::null(),
            instance: ptr::null_mut(),
            refuel: ptr::null_mut(),
            shared: Rc::new(Shared {
                host: RefCell::new(host),
                refused: Cell::new(None),
                fuel: Cell::new(ptr::null_mut()),
                lanes: RefCell::new(None),
                stopped: Cell::new(None),
            }),
            update: ptr::null_mut(),
            _compiled: compiled,
        };
        let module = vm._compiled.module;
        unsafe {
            vm.instance =
                made(|why, room| ffi::wasm_runtime_instantiate(module, STACK, 0, why, room))?;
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
                    module,
                    main: vm.instance,
                };
                *vm.shared.lanes.borrow_mut() = Some(Lanes::new(seed)?);
            }
        }
        vm.refuel = find(vm.instance, REFUEL).ok_or(ScriptError::MissingExport(REFUEL))?;
        vm.update = find(vm.instance, UPDATE).ok_or(ScriptError::MissingExport(UPDATE))?;

        Ok(vm)
    }

    fn call<const N: usize>(
        &mut self,
        function: ffi::wasm_function_inst_t,
        mut args: [u32; N],
    ) -> bool {
        unsafe { ffi::wasm_runtime_call_wasm(self.env, function, N as u32, args.as_mut_ptr()) }
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.shared.host.borrow_mut())
    }

    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (crate::script::mailbox::SIZE + at) as usize;
        let memory = unsafe { memory(self.instance) }.unwrap();
        u32::from_le_bytes(memory[at..at + 4].try_into().unwrap())
    }

    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        let memory = unsafe { memory(self.instance) }.ok_or(ScriptError::Refused(OUTSIDE))?;
        drain(&mut self.shared.host.borrow_mut(), memory)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        unsafe { memory(self.instance) }
            .ok_or(OUTSIDE)
            .and_then(|memory| tell(memory, at, words))
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        let Some(function) = find(self.instance, name) else {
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

    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        let ran = self.call(self.update, [delta.to_bits(), fuel as u32]);

        self.finish(ran)
    }

    fn finish(&mut self, ran: bool) -> Result<(), ScriptError> {
        if ran {
            return self.drain();
        }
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
        self.shared.lanes.take();
        unsafe {
            if !self.env.is_null() {
                ffi::wasm_runtime_destroy_exec_env(self.env);
            }
            if !self.instance.is_null() {
                ffi::wasm_runtime_deinstantiate(self.instance);
            }
        }
    }
}

#[cfg(all(script_wamr, test))]
pub(crate) mod counts {
    extern "C" {
        fn dotlottie_take_merged(which: u32) -> u32;
    }

    pub(crate) fn merged() -> [u32; 3] {
        [0, 1, 2].map(|which| unsafe { dotlottie_take_merged(which) })
    }
}
