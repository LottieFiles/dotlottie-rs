use std::{
    cell::{Cell, RefCell},
    ptr,
    sync::{Mutex, PoisonError},
};

use js_sys::{
    Array, Error, Function, Object, Reflect, Uint32Array, Uint8Array,
    WebAssembly::{self, Global, Instance, Module},
};
use wasm_bindgen::prelude::*;

use crate::scene::Refused;
use crate::script::{
    host::{Answer, Host, Memory, Taken, OUTSIDE},
    link::{stacks, Script, Sharing, FLUSH, FUEL, MEMORY, PLACE, REFUEL},
    mailbox::{self, ANSWER, IDS, IDS_LEN, TAPE, TAPE_END, TAPE_LEN},
    ScriptError,
};

#[path = "web_lanes.rs"]
mod lanes;

#[path = "web_crew.rs"]
pub(crate) mod workers;

use lanes::{can_share, Lanes};
pub(crate) use workers::Program;

pub(crate) fn sharing() -> Sharing {
    Sharing::Imported {
        is_shared: can_share(),
    }
}

const SIMD: &[u8] =
    b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x0a\x09\x01\x07\0\x41\0\xfd\x0f\x1a\x0b";

#[wasm_bindgen]
extern "C" {
    type Exports;

    #[wasm_bindgen(method, catch, js_name = "dotlottie:update")]
    fn update(this: &Exports, delta: f32, fuel: i32) -> Result<(), JsValue>;
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = "Worker")]
    type Thread;
    #[wasm_bindgen(constructor, js_class = "Worker", catch)]
    fn new(url: &str) -> Result<Thread, JsValue>;
    #[wasm_bindgen(method, catch, js_name = "postMessage")]
    fn post(this: &Thread, message: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch, js_name = "postMessage")]
    fn post_with(this: &Thread, message: &JsValue, given: &Array) -> Result<(), JsValue>;
    #[wasm_bindgen(method, setter)]
    fn set_onmessage(this: &Thread, heard: Option<&Function>);
    #[wasm_bindgen(method, setter)]
    fn set_onerror(this: &Thread, failed: Option<&Function>);
    #[wasm_bindgen(method)]
    fn terminate(this: &Thread);

    type Blob;
    #[wasm_bindgen(constructor, catch)]
    fn new(parts: &Array) -> Result<Blob, JsValue>;
    #[wasm_bindgen(js_namespace = URL, js_name = "createObjectURL", catch)]
    fn url_of(blob: &Blob) -> Result<String, JsValue>;
}

const THREAD: &str = include_str!("threads.js");

fn close(thread: &Thread) {
    let _ = object(&[("isOver", &true.into())]).and_then(|over| thread.post(&over));
}

fn object(of: &[(&str, &JsValue)]) -> Result<JsValue, JsValue> {
    let object = Object::new();
    for (name, value) in of {
        Reflect::set(&object, &(*name).into(), value)?;
    }

    Ok(object.into())
}

static URL: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn set_threads_url(url: &str) {
    *URL.lock().unwrap_or_else(PoisonError::into_inner) = Some(url.into());
}

fn threads_url() -> Result<String, JsValue> {
    let mut url = URL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(url) = &*url {
        return Ok(url.clone());
    }
    let made = url_of(&Blob::new(&Array::of1(&THREAD.into()))?)?;

    Ok(url.insert(made).clone())
}

fn cores() -> u32 {
    let get = |of: &JsValue, name: &str| Reflect::get(of, &name.into()).unwrap_or_default();
    let navigator = get(&js_sys::global(), "navigator");
    let cores = get(&navigator, "hardwareConcurrency").as_f64();

    cores.map_or(1, |cores| cores as u32)
}

struct Bytes {
    memory: WebAssembly::Memory,
    all: Uint8Array,
    words: Uint32Array,
    shared: Option<JsValue>,
}

impl Bytes {
    fn new(memory: WebAssembly::Memory, is_shared: bool) -> Self {
        let buffer = memory.buffer();

        Self {
            all: Uint8Array::new(&buffer),
            words: Uint32Array::new(&buffer),
            shared: is_shared.then_some(buffer),
            memory,
        }
    }

    fn refresh(&mut self) {
        let is_new = match &self.shared {
            Some(buffer) => self.memory.buffer() != *buffer,
            None => self.all.length() == 0,
        };
        if is_new {
            *self = Self::new(self.memory.clone(), self.shared.is_some());
        }
    }

    fn range(&self, at: u32, len: u32) -> Result<Uint8Array, Refused> {
        let at = at.checked_add(mailbox::SIZE).ok_or(OUTSIDE)?;
        let end = at.checked_add(len).ok_or(OUTSIDE)?;
        if end > self.all.length() {
            return Err(OUTSIDE);
        }

        Ok(self.all.subarray(at, end))
    }

    fn take_tape<'t>(&self, tape: &'t mut Vec<u32>) -> &'t [u8] {
        let len = self.words.get_index(TAPE_END / 4).min(TAPE_LEN);
        if len == 0 {
            return &[];
        }
        self.words.set_index(TAPE_END / 4, 0);

        self.copy(TAPE, len, tape)
    }

    fn copy<'t>(&self, at: u32, len: u32, to: &'t mut Vec<u32>) -> &'t [u8] {
        let words = len.div_ceil(4) as usize;
        if to.len() < words {
            to.resize(words, 0);
        }
        let (_, bytes, _) = unsafe { to.align_to_mut::<u8>() };
        let bytes = &mut bytes[..len as usize];
        self.all.subarray(at, at + len).copy_to(bytes);

        bytes
    }
}

impl Memory for Bytes {
    fn read<'a>(&'a self, at: u32, len: u32, scratch: &'a mut Vec<u32>) -> Option<&'a [u8]> {
        let at = at.checked_add(mailbox::SIZE)?;
        let end = at.checked_add(len)?;
        if end > self.all.length() {
            return None;
        }

        Some(self.copy(at, len, scratch))
    }
}

struct Shared {
    bytes: Bytes,
    fuel: Global,
    host: Host,
    refused: Option<Refused>,
    tape: Vec<u32>,
    lanes: Option<Lanes>,
    stopped: Option<ScriptError>,
}

impl Shared {
    fn run_jobs(&mut self, count: u32) -> Result<(), Refused> {
        let lanes = self.lanes.as_mut().ok_or("jobs, and has none")?;
        lanes.place(stacks(self.bytes.all.length() as usize));
        let words = &self.bytes.words;
        let ids = words.get_index(IDS_LEN / 4);
        words.set_index(TAPE_END / 4, u32::MAX);
        words.set_index(IDS_LEN / 4, 0);
        let fuel = self.fuel.value().as_f64().unwrap_or(-1.0) as i32;
        let ran = lanes.run(count, fuel);
        words.set_index(TAPE_END / 4, 0);
        words.set_index(IDS_LEN / 4, ids);
        match ran {
            Ok(left) => {
                self.fuel.set_value(&left.into());
                Ok(())
            }
            Err(why) => {
                self.stopped = Some(why);
                Err("jobs that did not end")
            }
        }
    }

    fn drain(&mut self) -> Result<u32, Refused> {
        self.bytes.refresh();
        let tape = self.bytes.take_tape(&mut self.tape);
        let answer = match self.host.replay(tape)? {
            Some(far) => self.host.far(&far, &self.bytes)?,
            None => Answer::default(),
        };
        if let Some(copy) = &answer.copy {
            let bytes = self.host.copied(copy)?;
            self.bytes
                .range(copy.at, bytes.len() as u32)?
                .copy_from(bytes);
        }
        if let Some(Taken { worker, len, at }) = answer.message {
            let message = self.host.workers.take(worker)?;
            let message = Uint8Array::new(&message);
            if message.length() != len {
                return Err(OUTSIDE);
            }
            self.bytes.range(at, len)?.set(&message, 0);
        }
        if let Some(words) = answer.words {
            for (at, number) in (ANSWER / 4..).zip(words) {
                self.bytes.words.set_index(at, number);
            }
        }
        if let Some(ids) = self.host.ids()? {
            let from = IDS / 4;
            self.bytes
                .words
                .subarray(from, from + ids.len() as u32)
                .copy_from(ids);
            self.bytes.words.set_index(IDS_LEN / 4, ids.len() as u32);
        }

        if answer.jobs > 0 {
            self.run_jobs(answer.jobs)?;
        }

        Ok(answer.number)
    }
}

thread_local! {
    static RUNNING: Cell<*const RefCell<Shared>> = const { Cell::new(ptr::null()) };
}

const HEADROOM: u32 = 64;

macro_rules! holding {
    ($call:expr; $($held:ident)*;) => {{
        let mut sum = f64::from($call);
        $(sum += $held;)*
        sum as u32
    }};
    ($call:expr; $($held:ident)*; $row:literal $($rows:literal)*) => {{
        static ROW: [f64; 8] = [$row as f64; 8];
        let at = |nth: usize| unsafe { (&raw const ROW[nth]).read_volatile() };
        let (a, b, c, d) = (at(0), at(1), at(2), at(3));
        let (e, f, g, h) = (at(4), at(5), at(6), at(7));
        holding!($call; $($held)* a b c d e f g h; $($rows)*)
    }};
}

#[inline(never)]
fn reach(depth: u32) -> u32 {
    static NEVER: u32 = 0;

    if depth == 0 {
        return 0;
    }
    if unsafe { (&raw const NEVER).read_volatile() } != 0 {
        return holding!(reach(depth ^ 1);; 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
            16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);
    }
    reach(depth - 1).rotate_left(5) ^ depth
}

#[no_mangle]
extern "C" fn dotlottie_script_flush() -> i32 {
    if reach(HEADROOM) == 0 {
        return 0;
    }
    flush()
}

#[inline(never)]
fn flush() -> i32 {
    let shared = RUNNING.get();
    if shared.is_null() {
        return 0;
    }
    let mut shared = unsafe { &*shared }.borrow_mut();
    if shared.refused.is_some() {
        return 0;
    }
    match shared.drain() {
        Ok(answer) => answer as i32,
        Err(why) => {
            shared.refused = Some(why);
            shared.fuel.set_value(&JsValue::from(-1));
            0
        }
    }
}

pub(crate) struct Vm {
    exports: Exports,
    refuel: Function,
    shared: Box<RefCell<Shared>>,
}

fn said(thrown: &JsValue) -> String {
    match thrown.dyn_ref::<Error>() {
        Some(error) => error.message().into(),
        None => format!("{thrown:?}"),
    }
}

fn uncompiled(thrown: JsValue) -> ScriptError {
    let has_simd = WebAssembly::validate(&Uint8Array::from(SIMD)).unwrap_or(true);
    if has_simd {
        ScriptError::Compile(said(&thrown))
    } else {
        ScriptError::SimdUnsupported
    }
}

fn memory(least: u32, most: u32, is_shared: bool) -> Result<WebAssembly::Memory, JsValue> {
    let limits = Object::new();
    for (name, value) in [
        ("initial", least.into()),
        ("maximum", most.into()),
        ("shared", is_shared.into()),
    ] {
        Reflect::set(&limits, &name.into(), &value)?;
    }

    WebAssembly::Memory::new(&limits)
}

fn export<T: JsCast>(exports: &Object, name: &'static str) -> Result<T, ScriptError> {
    Reflect::get(exports, &name.into())
        .ok()
        .and_then(|export| export.dyn_into().ok())
        .ok_or(ScriptError::MissingExport(name))
}

impl Vm {
    pub(crate) fn new(linked: &Script, host: Host) -> Result<Self, ScriptError> {
        let code = Uint8Array::from(&linked.code[..]);
        let module = Module::new(&code).map_err(uncompiled)?;
        let mut host = host;
        if linked.has_workers {
            host.workers.have(Program::new(&module, linked));
        }
        let player = wasm_bindgen::exports().unchecked_into();
        let flush: Function = export(&player, "dotlottie_script_flush")?;
        let [functions, imports] = [Object::new(), Object::new()];
        Reflect::set(&functions, &FLUSH.1.into(), &flush).map_err(uncompiled)?;
        Reflect::set(&imports, &FLUSH.0.into(), &functions).map_err(uncompiled)?;
        let is_shared = can_share();
        let given = linked
            .jobs
            .map(|[least, most]| memory(least, most, is_shared));
        let given = given.transpose().map_err(uncompiled)?;
        if let Some(memory) = &given {
            Reflect::set(&functions, &MEMORY.1.into(), memory).map_err(uncompiled)?;
        }
        let instance = Instance::new(&module, &imports).map_err(uncompiled)?;
        let exports = instance.exports();
        let lanes = match &given {
            Some(memory) => {
                let place: Function = export(&exports, PLACE)?;
                place
                    .call0(&JsValue::UNDEFINED)
                    .map_err(|thrown| ScriptError::Trap(said(&thrown)))?;
                Some(Lanes::new(module, memory.clone(), &exports, is_shared)?)
            }
            None => None,
        };
        let bytes = match given {
            Some(memory) => Bytes::new(memory, is_shared),
            None => Bytes::new(export(&exports, "memory")?, false),
        };
        let shared = Shared {
            bytes,
            fuel: export(&exports, FUEL)?,
            host,
            refused: None,
            tape: Vec::new(),
            lanes,
            stopped: None,
        };

        Ok(Self {
            refuel: export(&exports, REFUEL)?,
            exports: exports.unchecked_into(),
            shared: Box::new(RefCell::new(shared)),
        })
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.shared.get_mut().host)
    }

    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        self.shared
            .get_mut()
            .drain()
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        let bytes = &mut self.shared.get_mut().bytes;
        bytes.refresh();
        let from = at / 4;
        bytes
            .words
            .subarray(from, from + words.len() as u32)
            .copy_from(words);

        Ok(())
    }

    pub(crate) fn run(
        &mut self,
        name: &'static str,
        args: &[f32],
        fuel: i32,
    ) -> Result<(), ScriptError> {
        let Ok(function) = export::<Function>(self.exports.unchecked_ref(), name) else {
            return Ok(());
        };
        let args = args.iter().copied().map(JsValue::from).collect();
        self.enter(|vm| {
            vm.refuel.call1(&JsValue::UNDEFINED, &fuel.into())?;
            function.apply(&JsValue::UNDEFINED, &args).map(drop)
        })
    }

    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        self.enter(|vm| vm.exports.update(delta, fuel))
    }

    fn enter(&mut self, run: impl FnOnce(&Self) -> Result<(), JsValue>) -> Result<(), ScriptError> {
        let before = RUNNING.replace(&raw const *self.shared);
        let ran = run(self);
        RUNNING.set(before);

        let shared = self.shared.get_mut();
        if let Some(why) = shared.stopped.take() {
            return Err(why);
        }
        if let Some(why) = shared.refused.take() {
            return Err(ScriptError::Refused(why));
        }
        match ran {
            Ok(()) => self.drain(),
            Err(_) if shared.fuel.value().as_f64().is_some_and(|left| left < 0.0) => {
                Err(ScriptError::OutOfFuel)
            }
            Err(thrown) => Err(ScriptError::Trap(said(&thrown))),
        }
    }
}
