use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr, CString},
    ptr,
    rc::Rc,
    sync::OnceLock,
};

use crate::scene::Refused;
use crate::script::{
    host::{drain, tell, Host, OUTSIDE},
    link::{Script, FLUSH, FUEL, REFUEL, UPDATE},
    ScriptError,
};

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

struct Shared {
    host: RefCell<Host>,
    refused: Cell<Option<Refused>>,
}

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

struct Compiled {
    module: ffi::wasm_module_t,
    _linked: Vec<u8>,
}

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
    _compiled: Compiled,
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
    let shared = &*shared;
    let done = memory(instance)
        .ok_or(OUTSIDE)
        .and_then(|memory| drain(&mut shared.host.borrow_mut(), memory));

    match done {
        Ok(answer) => answer as i32,
        Err(why) => {
            shared.refused.set(Some(why));
            ffi::wasm_runtime_set_exception(instance, c"refused".as_ptr());
            0
        }
    }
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
        let compiled = Compiled::new(script.code.clone())?;
        let mut vm = Self {
            env: ptr::null_mut(),
            fuel: ptr::null(),
            instance: ptr::null_mut(),
            refuel: ptr::null_mut(),
            shared: Rc::new(Shared {
                host: RefCell::new(host),
                refused: Cell::new(None),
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
