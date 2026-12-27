use std::{
    cell::{Cell, RefCell},
    ptr,
};

use js_sys::{
    Error, Function, Object, Reflect, Uint32Array, Uint8Array,
    WebAssembly::{self, Global, Instance, Module},
};
use wasm_bindgen::prelude::*;

use crate::scene::Refused;
use crate::script::{
    host::{Answer, Host, Memory, OUTSIDE},
    link::{Script, FLUSH, FUEL, REFUEL},
    mailbox::{self, ANSWER, IDS, IDS_LEN, TAPE, TAPE_END, TAPE_LEN},
    ScriptError,
};

const SIMD: &[u8] =
    b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x0a\x09\x01\x07\0\x41\0\xfd\x0f\x1a\x0b";

#[wasm_bindgen]
extern "C" {
    type Exports;

    #[wasm_bindgen(method, catch, js_name = "dotlottie:update")]
    fn update(this: &Exports, delta: f32, fuel: i32) -> Result<(), JsValue>;
}

struct Bytes {
    memory: WebAssembly::Memory,
    all: Uint8Array,
    words: Uint32Array,
}

impl Bytes {
    fn new(memory: WebAssembly::Memory) -> Self {
        let buffer = memory.buffer();

        Self {
            all: Uint8Array::new(&buffer),
            words: Uint32Array::new(&buffer),
            memory,
        }
    }

    fn refresh(&mut self) {
        if self.all.length() == 0 {
            *self = Self::new(self.memory.clone());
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
}

impl Shared {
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
        let player = wasm_bindgen::exports().unchecked_into();
        let flush: Function = export(&player, "dotlottie_script_flush")?;
        let [functions, imports] = [Object::new(), Object::new()];
        Reflect::set(&functions, &FLUSH.1.into(), &flush).map_err(uncompiled)?;
        Reflect::set(&imports, &FLUSH.0.into(), &functions).map_err(uncompiled)?;
        let instance = Instance::new(&module, &imports).map_err(uncompiled)?;
        let exports = instance.exports();
        let shared = Shared {
            bytes: Bytes::new(export(&exports, "memory")?),
            fuel: export(&exports, FUEL)?,
            host,
            refused: None,
            tape: Vec::new(),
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
