//! What runs a script's jobs in a browser: workers over the script's memory, as in
//! `lane.js`, where a page may share memory, and the thread that asked. That may be a
//! page's, which may not sleep: it takes jobs as the workers do, so it never waits for one
//! that has not started, and where there are none it does them all.
//!
//! All players of a thread share its workers. They run on that thread, so the jobs of only
//! one script are on at a time.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{atomic::Ordering, OnceLock},
};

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
    mailbox,
    runtime::THREADS,
    ScriptError,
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

/// The text of a worker: it has an instance of its own of each script's module, over the
/// one memory of the script. What it does is in `lanes.rs`, for native. It is a part of
/// the player, so what there is to say of it is here.
///
/// It waits by the ticket, asleep, and hears of no message meanwhile. So one to all of
/// them is counted, and those that have not read as many go and do.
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
/// Which script the jobs are of.
const SCRIPT: u32 = 8;
/// How many messages each worker was sent.
const MAIL: u32 = 9;
const WORDS: u32 = 40;
/// Bytes of what the threads share.
const LEN: u32 = WORDS + 128;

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

fn message(of: &[(&str, &JsValue)]) -> Result<JsValue, JsValue> {
    let message = Object::new();
    for (name, value) in of {
        Reflect::set(&message, &(*name).into(), value)?;
    }

    Ok(message.into())
}

/// The workers, for as long as a script has it.
struct Pool {
    control: SharedArrayBuffer,
    ints: Int32Array,
    round: Cell<i32>,
    scripts: Cell<u32>,
    workers: Vec<Worker>,
}

impl Pool {
    fn get() -> Rc<Self> {
        thread_local! {
            static POOL: RefCell<Weak<Pool>> = const { RefCell::new(Weak::new()) };
        }

        POOL.with_borrow_mut(|pool| {
            pool.upgrade().unwrap_or_else(|| {
                let made = Rc::new(Self::new());
                *pool = Rc::downgrade(&made);
                made
            })
        })
    }

    /// Starts the workers. Where one cannot be, there are fewer. They begin once the page
    /// is let go, so for some frames all is done here.
    fn new() -> Self {
        let control = SharedArrayBuffer::new(LEN);
        let mut pool = Self {
            ints: Int32Array::new_with_byte_offset_and_length(&control, 0, WORDS / 4),
            control,
            round: Cell::new(0),
            scripts: Cell::new(0),
            workers: Vec::new(),
        };
        let get = |of: &JsValue, name: &str| Reflect::get(of, &name.into()).unwrap_or_default();
        let navigator = get(&js_sys::global(), "navigator");
        let cores = get(&navigator, "hardwareConcurrency").as_f64();
        let cores = cores.map_or(1, |cores| cores as u32);
        for index in 1..cores.min(THREADS.load(Ordering::Relaxed)).min(MAX_LANES) {
            let start = || {
                let worker = Worker::new(lane_url()?)?;
                worker.post(&message(&[
                    ("control", pool.control.as_ref()),
                    ("index", &index.into()),
                ])?)?;
                Ok::<_, JsValue>(worker)
            };
            let Ok(worker) = start() else {
                break;
            };
            pool.workers.push(worker);
        }
        pool.ints.set_index(MAIL, 1);

        pool
    }

    /// Sends all workers a message, and has them read it.
    fn post(&self, message: &JsValue) -> Result<(), JsValue> {
        if self.workers.is_empty() {
            return Ok(());
        }
        for worker in &self.workers {
            worker.post(message)?;
        }
        Atomics::add(&self.ints, MAIL, 1)?;

        // One that saw no message sleeps only while the ticket is what it was.
        self.begin(0)
    }

    /// Has a round of `count` jobs on.
    fn begin(&self, count: u32) -> Result<(), JsValue> {
        self.round.set(self.round.get() % 0x7FFF + 1);
        let ticket = self.round.get() << 16 | count as i32;
        Atomics::store(&self.ints, TICKET, ticket)?;
        Atomics::notify(&self.ints, TICKET)?;

        Ok(())
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for worker in &self.workers {
            worker.terminate();
        }
    }
}

/// What the workers know a script by.
struct Shared {
    pool: Rc<Pool>,
    script: u32,
    /// Its globals: each is in one of the two.
    numbers: Float64Array,
    wide: BigInt64Array,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // They are to let go of its memory. If not, they do so when they end.
        let _ = message(&[("script", &self.script.into())]).and_then(|gone| self.pool.post(&gone));
    }
}

pub(super) struct Lanes {
    fuel: Global,
    /// The script's, and those of the instance here that runs jobs.
    globals: Vec<(Global, Global)>,
    job: Function,
    memory: Memory,
    /// `None` where there are to be no other threads.
    shared: Option<Shared>,
    /// The stack pointer of the instance here.
    stack: Option<Global>,
    /// Where the stacks of the threads are, for `stack_top`, once there are any.
    stacks: Option<u32>,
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
        let share = || {
            let kept = SharedArrayBuffer::new(8 * globals.len().max(1) as u32);
            let pool = Pool::get();
            pool.scripts.set(pool.scripts.get().wrapping_add(1));
            let script = pool.scripts.get();
            pool.post(&message(&[
                ("script", &script.into()),
                ("module", module.as_ref()),
                ("memory", memory.as_ref()),
                ("kept", kept.as_ref()),
            ])?)?;

            Ok::<_, JsValue>(Shared {
                pool,
                script,
                numbers: Float64Array::new(&kept),
                wide: BigInt64Array::new(&kept),
            })
        };
        // Without them, all is done here.
        let shared = is_shared.then(share).and_then(Result::ok);

        Ok(Self {
            fuel: export(&own, FUEL)?,
            globals,
            job: export(&own, JOB)?,
            memory,
            shared,
            stack: Reflect::get(&own, &STACK.into())
                .ok()
                .and_then(|stack| stack.dyn_into().ok()),
            stacks: None,
            _flush: refuse,
        })
    }

    /// Has the stacks of all threads after what the script has of memory.
    pub(super) fn place(&mut self) -> Result<(), Refused> {
        if self.stacks.is_some() {
            return Ok(());
        }
        let lanes = if self.shared.is_some() { MAX_LANES } else { 1 };
        let growing: &Growing = self.memory.unchecked_ref();
        let pages = growing.grow(lanes * STACK_PAGES).map_err(|_| NO_STACKS)?;
        self.stacks = Some((pages << 16) - mailbox::SIZE);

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
    pub(super) fn run(&self, count: u32, fuel: i32) -> Result<i32, ScriptError> {
        let shared = self.shared.as_ref().filter(|shared| {
            let is_split = count > 1 && THREADS.load(Ordering::Relaxed) > 1;
            is_split && !shared.pool.workers.is_empty()
        });
        let Some(shared) = shared else {
            return (0..count).try_fold(fuel, |left, nth| self.job(nth, left));
        };
        let mut failure = None;
        let ran = self.share(shared, count, fuel, &mut failure);
        if let Some(why) = failure {
            return Err(why);
        }
        // Nothing of it throws, on views that are whole and of numbers.
        ran.map_err(|thrown| ScriptError::Trap(said(&thrown)))?
    }

    fn share(
        &self,
        shared: &Shared,
        count: u32,
        fuel: i32,
        failure: &mut Option<ScriptError>,
    ) -> Result<Result<i32, ScriptError>, JsValue> {
        let Shared { pool, .. } = shared;
        let ints = &pool.ints;
        for (nth, (global, _)) in (0..).zip(&self.globals) {
            let value = global.value();
            match value.as_f64() {
                Some(number) => shared.numbers.set_index(nth, number),
                None => shared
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
            (SCRIPT, shared.script as i32),
            (STACKS, self.stacks.unwrap_or_default() as i32),
        ] {
            ints.set_index(at, number);
        }
        // Every job of the round before is done, so nothing reads the above until this
        // says there are jobs.
        pool.begin(count)?;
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
                let words = Uint8Array::new_with_byte_offset_and_length(&pool.control, WORDS, len);
                let words = String::from_utf8_lossy(&words.to_vec()).into_owned();
                Err(ScriptError::Trap(words))
            }
        })
    }
}
