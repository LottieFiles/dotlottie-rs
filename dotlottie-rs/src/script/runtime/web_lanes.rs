//! What runs a script's jobs in a browser: workers over the script's memory, as in
//! `lane.js`, where a page may share memory, and the thread that asked. That may be a
//! page's, which may not sleep: it takes jobs as the workers do, so it never waits for one
//! that has not started, and where there are none it does them all.

use std::sync::OnceLock;

use js_sys::{
    Array, Atomics, BigInt64Array, Float64Array, Function, Int32Array, Object, Reflect,
    SharedArrayBuffer, Uint8Array,
    WebAssembly::{Global, Instance, Memory, Module},
};
use wasm_bindgen::prelude::*;

use super::{export, said, uncompiled};
use crate::scene::Refused;
use crate::script::{
    host::NO_STACKS,
    link::{
        kept, out_of_stack, stack_overflow, stack_top, FLUSH, FUEL, JOB, MAX_LANES, MEMORY, STACK,
        STACK_PAGES,
    },
    mailbox, ScriptError,
};

#[wasm_bindgen]
extern "C" {
    type Worker;
    #[wasm_bindgen(constructor, catch)]
    fn new(url: &str) -> Result<Worker, JsValue>;
    #[wasm_bindgen(method, catch, js_name = "postMessage")]
    fn post(this: &Worker, message: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(method)]
    fn terminate(this: &Worker);

    type Blob;
    #[wasm_bindgen(constructor, catch)]
    fn new(parts: &Array) -> Result<Blob, JsValue>;
    #[wasm_bindgen(js_namespace = URL, js_name = "createObjectURL", catch)]
    fn url_of(blob: &Blob) -> Result<String, JsValue>;

    /// A memory that may refuse to grow.
    type Growing;
    #[wasm_bindgen(method, catch)]
    fn grow(this: &Growing, pages: u32) -> Result<u32, JsValue>;
}

/// The text of a worker: an instance of its own of the script's module, over the one
/// memory of the script. What it does is in `lanes.rs`, for native. It is a part of the
/// player, so what there is to say of it is here.
///
/// Between rounds it looks for the next for 20 microseconds, by the clock, and then
/// sleeps. One look takes WebKit a fifth of one, and workers that look are in the way of
/// those that still have a job.
const LANE: &str = include_str!("lane.js");

// Where what the threads share has each number. `lane.js` has the same.
/// The round, and below that how many of its jobs are not started: in one number, so that
/// a job is only ever taken from the round that is on.
const TICKET: u32 = 0;
const COUNT: u32 = 1;
const DONE: u32 = 2;
/// Whether a job failed: 1 for fuel, 2 in a worker, 3 here, 4 in a worker for its stack.
const FAILED: u32 = 3;
/// The fuel there was.
const LEFT: u32 = 4;
const STACKS: u32 = 5;
/// What the jobs used of it, in sixteens.
const SPENT: u32 = 6;
/// How long what is said of the job that failed is.
const SAID: u32 = 7;
/// Bytes of what the threads share before the globals.
const HEAD: u32 = 160;

/// Whether memory may be shared with a worker: a page has to ask for it, by its headers.
pub(super) fn can_share() -> bool {
    let is = |name: &str| Reflect::get(&js_sys::global(), &name.into()).unwrap_or_default();

    is("crossOriginIsolated").is_truthy()
        && is("SharedArrayBuffer").is_function()
        && is("Worker").is_function()
}

/// Where a worker is loaded from: one address for as long as the page is there.
fn lane_url() -> Result<&'static str, JsValue> {
    static URL: OnceLock<String> = OnceLock::new();

    if let Some(url) = URL.get() {
        return Ok(url);
    }
    let url = url_of(&Blob::new(&Array::of1(&LANE.into()))?)?;

    Ok(URL.get_or_init(|| url))
}

/// What the threads share.
struct Control {
    buffer: SharedArrayBuffer,
    ints: Int32Array,
    numbers: Float64Array,
    wide: BigInt64Array,
}

pub(super) struct Lanes {
    /// `None` where there are to be no other threads.
    control: Option<Control>,
    fuel: Global,
    /// The script's, and those of the instance here that runs jobs.
    globals: Vec<(Global, Global)>,
    has_started: bool,
    job: Function,
    memory: Memory,
    module: Module,
    round: i32,
    /// The stack pointer of the instance here.
    stack: Option<Global>,
    /// Where the stacks of the threads are, for `stack_top`, once there are any.
    stacks: Option<u32>,
    workers: Vec<Worker>,
    _flush: Closure<dyn Fn() -> i32>,
}

impl Lanes {
    pub(super) fn new(
        module: Module,
        memory: Memory,
        exports: &Object,
        is_shared: bool,
    ) -> Result<Self, ScriptError> {
        // It throws in a job, whose caller is here and catches it.
        let refuse: Box<dyn Fn() -> i32> =
            Box::new(|| wasm_bindgen::throw_str("a job called the player"));
        let refuse = Closure::wrap(refuse);
        let [functions, imports] = [Object::new(), Object::new()];
        Reflect::set(&functions, &FLUSH.1.into(), refuse.as_ref()).map_err(uncompiled)?;
        Reflect::set(&functions, &MEMORY.1.into(), &memory).map_err(uncompiled)?;
        Reflect::set(&imports, &FLUSH.0.into(), &functions).map_err(uncompiled)?;
        let own = Instance::new(&module, &imports).map_err(uncompiled)?;
        let own = own.exports();
        let global = |of: &Object, nth: usize| {
            let found = Reflect::get(of, &kept(nth).into()).ok()?;
            found.dyn_into::<Global>().ok()
        };
        let globals: Vec<_> = (0..)
            .map_while(|nth| Some((global(exports, nth)?, global(&own, nth)?)))
            .collect();
        let control = is_shared.then(|| {
            let buffer = SharedArrayBuffer::new(HEAD + 8 * globals.len() as u32);
            Control {
                ints: Int32Array::new_with_byte_offset_and_length(&buffer, 0, HEAD / 4),
                numbers: Float64Array::new_with_byte_offset(&buffer, HEAD),
                wide: BigInt64Array::new_with_byte_offset(&buffer, HEAD),
                buffer,
            }
        });

        Ok(Self {
            control,
            fuel: export(&own, FUEL)?,
            globals,
            has_started: false,
            job: export(&own, JOB)?,
            memory,
            module,
            round: 0,
            stack: Reflect::get(&own, &STACK.into())
                .ok()
                .and_then(|stack| stack.dyn_into().ok()),
            stacks: None,
            workers: Vec::new(),
            _flush: refuse,
        })
    }

    /// Has the stacks of all threads after what the script has of memory.
    pub(super) fn place(&mut self) -> Result<(), Refused> {
        if self.stacks.is_some() {
            return Ok(());
        }
        let lanes = if self.control.is_some() { MAX_LANES } else { 1 };
        let growing: &Growing = self.memory.unchecked_ref();
        let pages = growing.grow(lanes * STACK_PAGES).map_err(|_| NO_STACKS)?;
        self.stacks = Some((pages << 16) - mailbox::SIZE);

        Ok(())
    }

    /// Starts the workers. Where one cannot be, there are fewer. They begin once the page
    /// is let go, so for some frames all is done here.
    fn start(&mut self) -> Result<(), JsValue> {
        let Some(control) = &self.control else {
            return Ok(());
        };
        let stacks = self.stacks.unwrap_or_default();
        control.ints.set_index(STACKS, stacks as i32);
        let url = lane_url()?;
        let navigator = Reflect::get(&js_sys::global(), &"navigator".into())?;
        let cores = Reflect::get(&navigator, &"hardwareConcurrency".into())?;
        let cores = cores.as_f64().map_or(1, |cores| cores as u32);
        for index in 1..cores.min(MAX_LANES) {
            let message = Object::new();
            for (name, value) in [
                ("module", self.module.as_ref()),
                ("memory", self.memory.as_ref()),
                ("control", control.buffer.as_ref()),
                ("index", &index.into()),
            ] {
                Reflect::set(&message, &name.into(), value)?;
            }
            let worker = Worker::new(url)?;
            worker.post(&message)?;
            self.workers.push(worker);
        }

        Ok(())
    }

    /// Runs one job here, and answers what is left of `fuel`.
    fn job(&self, nth: u32, fuel: i32) -> Result<i32, ScriptError> {
        for (from, own) in &self.globals {
            own.set_value(&from.value());
        }
        let top = stack_top(self.stacks.unwrap_or_default(), 0);
        if let Some(stack) = &self.stack {
            stack.set_value(&top.into());
        }
        self.fuel.set_value(&fuel.into());
        let ran = self.job.call1(&JsValue::UNDEFINED, &nth.into());
        let left = self.fuel.value().as_f64().unwrap_or(-1.0) as i32;

        match ran {
            Ok(_) => Ok(left),
            Err(_) if left < 0 => Err(ScriptError::OutOfFuel),
            Err(thrown) => {
                let stack = self.stack.as_ref().and_then(|at| at.value().as_f64());
                let overflow = stack.and_then(|stack| stack_overflow(stack as i32 as u32, top));
                Err(overflow.unwrap_or_else(|| ScriptError::Trap(said(&thrown))))
            }
        }
    }

    /// Runs `count` jobs, with at most `fuel`, and answers how much of it is left.
    pub(super) fn run(&mut self, count: u32, fuel: i32) -> Result<i32, ScriptError> {
        if count > 1 && !self.has_started {
            self.has_started = true;
            // Without them, all is done here.
            let _ = self.start();
        }
        if self.workers.is_empty() {
            return (0..count).try_fold(fuel, |left, nth| self.job(nth, left));
        }
        let mut failure = None;
        let ran = self.share(count, fuel, &mut failure);
        if let Some(why) = failure {
            return Err(why);
        }
        // Nothing of it throws, on views that are whole and of numbers.
        ran.map_err(|thrown| ScriptError::Trap(said(&thrown)))?
    }

    fn share(
        &mut self,
        count: u32,
        fuel: i32,
        failure: &mut Option<ScriptError>,
    ) -> Result<Result<i32, ScriptError>, JsValue> {
        let Some(control) = &self.control else {
            return Ok(Ok(fuel));
        };
        let ints = &control.ints;
        for (nth, (global, _)) in (0..).zip(&self.globals) {
            let value = global.value();
            match value.as_f64() {
                Some(number) => control.numbers.set_index(nth, number),
                None => control
                    .wide
                    .set_index(nth, value.try_into().unwrap_or_default()),
            }
        }
        for (at, number) in [
            (COUNT, count as i32),
            (DONE, 0),
            (FAILED, 0),
            (LEFT, fuel),
            (SPENT, 0),
        ] {
            ints.set_index(at, number);
        }
        // Every job of the round before is done, so nothing reads the above until this
        // says there are jobs.
        self.round = self.round % 0x7FFF + 1;
        Atomics::store(ints, TICKET, self.round << 16 | count as i32)?;
        Atomics::notify(ints, TICKET)?;
        loop {
            let ticket = Atomics::load(ints, TICKET)?;
            let left = ticket & 0xFFFF;
            if left == 0 {
                break;
            }
            if Atomics::compare_exchange(ints, TICKET, ticket, ticket - 1)? != ticket {
                continue;
            }
            if Atomics::load(ints, FAILED)? == 0 {
                let left_fuel = i64::from(fuel) - 16 * i64::from(Atomics::load(ints, SPENT)?);
                let ran = match i32::try_from(left_fuel) {
                    Ok(before @ 0..) => self
                        .job(count - left as u32, before)
                        .map(|after| (before - after + 15) >> 4),
                    _ => Err(ScriptError::OutOfFuel),
                };
                match ran {
                    Ok(spent) => drop(Atomics::add(ints, SPENT, spent)?),
                    Err(why) => {
                        if Atomics::compare_exchange(ints, FAILED, 0, 3)? == 0 {
                            *failure = Some(why);
                        }
                    }
                }
            }
            Atomics::add(ints, DONE, 1)?;
        }
        while Atomics::load(ints, DONE)? < count as i32 {
            std::hint::spin_loop();
        }

        Ok(match Atomics::load(ints, FAILED)? {
            0 => {
                let left = i64::from(fuel) - 16 * i64::from(Atomics::load(ints, SPENT)?);
                // It is counted in sixteens, so a little may be missing of what there was.
                Ok(left.max(0) as i32)
            }
            1 => Err(ScriptError::OutOfFuel),
            4 => Err(out_of_stack()),
            _ => {
                let len = ints.get_index(SAID) as u32;
                let words = Uint8Array::new_with_byte_offset_and_length(&control.buffer, 32, len);
                let words = String::from_utf8_lossy(&words.to_vec()).into_owned();
                Err(ScriptError::Trap(words))
            }
        })
    }
}

impl Drop for Lanes {
    fn drop(&mut self) {
        for worker in &self.workers {
            worker.terminate();
        }
    }
}
