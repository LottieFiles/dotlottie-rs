//! A linked script on JavaScriptCore, which is a part of macOS.
//!
//! It compiles a script only in an app with the entitlement
//! `com.apple.security.cs.allow-jit`, hardened or not. In any other the script
//! is interpreted, and takes ten to forty times as long.
//!
//! The C interface does not give out a script's memory, so the few functions of
//! [`GLUE`] copy to and from one the player shares with them.

use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_int, c_uint, c_void, CString},
    ptr,
};

use crate::scene::Refused;
use crate::script::{
    host::{Answer, Host, Memory, OUTSIDE},
    link::{Script, Sharing, FLUSH, FUEL, JOB, MEMORY, PLACE, REFUEL, UPDATE},
    mailbox::{self, ANSWER, IDS, IDS_LEN, TAPE, TAPE_END, TAPE_LEN},
    ScriptError,
};

/// Of nothing: here a script gets no workers, and is stopped once it asks for one.
pub(crate) enum Program {}

pub(crate) mod workers {
    use std::collections::VecDeque;

    use super::{Program, Refused, ScriptError};

    pub(crate) type Message = Vec<u8>;

    pub(crate) fn len(message: &Message) -> usize {
        message.len()
    }

    pub(crate) enum Worker {}

    impl Worker {
        pub(crate) fn start(program: &Program) -> Option<Self> {
            match *program {}
        }

        pub(crate) fn post(&mut self, _: &[u8]) -> Result<(), Refused> {
            match *self {}
        }

        pub(crate) fn collect(&mut self, _: &mut VecDeque<Message>) -> Result<(), ScriptError> {
            match *self {}
        }
    }
}

/// Whether the linker is to check that each access is in the memory.
///
/// Where it compiles, the engine leaves that to the machine, and does not catch
/// the fault of one that is not: macOS then ends the app.
pub(crate) const CHECKS_ACCESS: bool = true;

/// The C interface has no memory that threads share, so jobs run one after the other.
pub(crate) fn sharing() -> Sharing {
    Sharing::Imported { is_shared: false }
}

/// Makes the functions of [`Glue`]. `code` is the linked module, `shared` the
/// memory of [`Shared::copied`], and `flush` is [`flush`].
const GLUE: &str = r#"(function (code, shared, flush, at) {
    "use strict";
    const copied = new Uint8Array(shared), numbers = new Uint32Array(shared);
    let all, words;
    // A memory that grew has emptied its views.
    const view = () => {
        if (!all?.length) {
            all = new Uint8Array(memory.buffer);
            words = new Uint32Array(memory.buffer);
        }
    };
    const take = () => {
        view();
        const len = Math.min(words[at.TAPE_END >> 2], at.TAPE_LEN);
        words[at.TAPE_END >> 2] = 0;
        if (len > 0) copied.set(all.subarray(at.TAPE, at.TAPE + len));
        return len;
    };
    const given = at.JOBS
        && new WebAssembly.Memory({ initial: at.JOBS[0], maximum: at.JOBS[1] });
    const module = new WebAssembly.Module(code);
    const instance = (flush) => new WebAssembly.Instance(module, {
        [at.FLUSH[0]]: { [at.FLUSH[1]]: flush, [at.MEMORY]: given },
    }).exports;
    const exports = instance(() => flush(take()));
    const memory = given || exports.memory;
    // Has the jobs run by an instance of their own, each from the globals there are.
    let jobs;
    if (given) {
        exports[at.PLACE]();
        const own = instance(() => { throw new Error("a job called the player"); });
        const kept = [];
        for (let name; exports[name = `dotlottie:global:${kept.length}`];)
            kept.push([exports[name], own[name]]);
        const { [at.JOB]: job, [at.FUEL]: left } = own;
        jobs = (count) => {
            view();
            // See `close` in `host.rs`.
            const ids = words[at.IDS_LEN >> 2];
            words[at.TAPE_END >> 2] = -1;
            words[at.IDS_LEN >> 2] = 0;
            let most = fuel.value;
            try {
                for (let nth = 0; nth < count; nth++) {
                    for (const [from, to] of kept) to.value = from.value;
                    left.value = most;
                    job(nth);
                    most = left.value;
                }
            } catch (error) {
                if (left.value >= 0) throw error;
                most = -1;
            }
            words[at.TAPE_END >> 2] = 0;
            words[at.IDS_LEN >> 2] = ids;
            fuel.value = most;
            return most >= 0;
        };
    }
    const { [at.FUEL]: fuel, [at.REFUEL]: refuel, [at.UPDATE]: update } = exports;
    return [
        take,
        (delta, most) => { update(delta, most); return take(); },
        (name, most, ...args) => {
            if (!(name in exports)) return 0;
            refuel(most);
            exports[name](...args);
            return take();
        },
        (count) => {
            words.set(numbers.subarray(0, count), at.IDS >> 2);
            words[at.IDS_LEN >> 2] = count;
        },
        (from, len) => {
            if (from + len > all.length) return false;
            copied.set(all.subarray(from, from + len));
            return true;
        },
        () => fuel.value < 0,
        (count) => { words.set(numbers.subarray(0, count), at.ANSWER >> 2); },
        jobs ?? take,
        (to, len) => {
            view();
            if (to + len > all.length) return false;
            all.set(copied.subarray(0, len), to);
            return true;
        },
    ];
})"#;

const NO_IDS: Refused = "a call for nodes that could not be made";
const NO_ANSWER: Refused = "a call that could not be answered";
const NO_JOBS: Refused = "jobs that did not end";
const SPENT: Refused = "jobs that ran for too long";

#[repr(C)]
struct Context(c_void);
#[repr(C)]
struct Value(c_void);
#[repr(C)]
struct Text(c_void);

type Callback = unsafe extern "C" fn(
    *const Context,
    *const Value,
    *const Value,
    usize,
    *const *const Value,
    *mut *const Value,
) -> *const Value;
type Free = unsafe extern "C" fn(*mut c_void, *mut c_void);

#[link(name = "JavaScriptCore", kind = "framework")]
extern "C" {
    fn JSGlobalContextCreate(class: *const c_void) -> *mut Context;
    fn JSGlobalContextRelease(context: *mut Context);
    fn JSStringCreateWithUTF8CString(text: *const c_char) -> *mut Text;
    fn JSStringGetMaximumUTF8CStringSize(text: *const Text) -> usize;
    fn JSStringGetUTF8CString(text: *const Text, to: *mut c_char, len: usize) -> usize;
    fn JSStringRelease(text: *mut Text);
    fn JSEvaluateScript(
        context: *const Context,
        script: *const Text,
        this: *const Value,
        url: *const Text,
        line: c_int,
        thrown: *mut *const Value,
    ) -> *const Value;
    fn JSObjectCallAsFunction(
        context: *const Context,
        function: *const Value,
        this: *const Value,
        count: usize,
        args: *const *const Value,
        thrown: *mut *const Value,
    ) -> *const Value;
    fn JSObjectGetPropertyAtIndex(
        context: *const Context,
        object: *const Value,
        index: c_uint,
        thrown: *mut *const Value,
    ) -> *const Value;
    fn JSObjectMakeArrayBufferWithBytesNoCopy(
        context: *const Context,
        bytes: *mut c_void,
        len: usize,
        free: Option<Free>,
        with: *mut c_void,
        thrown: *mut *const Value,
    ) -> *const Value;
    fn JSObjectMakeFunctionWithCallback(
        context: *const Context,
        name: *const Text,
        callback: Callback,
    ) -> *const Value;
    fn JSValueMakeNumber(context: *const Context, number: f64) -> *const Value;
    fn JSValueMakeString(context: *const Context, text: *const Text) -> *const Value;
    fn JSValueProtect(context: *const Context, value: *const Value);
    fn JSValueToBoolean(context: *const Context, value: *const Value) -> bool;
    fn JSValueToNumber(
        context: *const Context,
        value: *const Value,
        thrown: *mut *const Value,
    ) -> f64;
    fn JSValueToStringCopy(
        context: *const Context,
        value: *const Value,
        thrown: *mut *const Value,
    ) -> *mut Text;
}

/// A context of its own, and all that is in it.
struct Engine(*mut Context);

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: it was created by `Vm::new`, and is named by nothing else.
        unsafe { JSGlobalContextRelease(self.0) };
    }
}

impl Engine {
    /// Has `with` read `text` as the engine's own.
    fn with_text<R>(text: &str, with: impl FnOnce(*mut Text) -> R) -> R {
        let text = CString::new(text).unwrap_or_default();
        // SAFETY: it ends in a 0, and is copied.
        let text = unsafe { JSStringCreateWithUTF8CString(text.as_ptr()) };
        let read = with(text);
        // SAFETY: it was just created.
        unsafe { JSStringRelease(text) };

        read
    }

    fn number(&self, number: impl Into<f64>) -> *const Value {
        // SAFETY: the context is alive.
        unsafe { JSValueMakeNumber(self.0, number.into()) }
    }

    /// What was thrown, in words.
    fn said(&self, thrown: *const Value) -> String {
        // SAFETY: the context is alive and the value is its. The buffer is as
        // long as the text says it may be.
        unsafe {
            let text = JSValueToStringCopy(self.0, thrown, ptr::null_mut());
            if text.is_null() {
                return "no reason is given".to_owned();
            }
            let mut bytes = vec![0_u8; JSStringGetMaximumUTF8CStringSize(text)];
            let len = JSStringGetUTF8CString(text, bytes.as_mut_ptr().cast(), bytes.len());
            JSStringRelease(text);
            bytes.truncate(len.saturating_sub(1));

            String::from_utf8_lossy(&bytes).into_owned()
        }
    }

    /// Calls a function of the context, with values of it.
    fn call(
        &self,
        function: *const Value,
        args: &[*const Value],
    ) -> Result<*const Value, *const Value> {
        let mut thrown = ptr::null();
        // SAFETY: the context is alive, and all the values are its.
        let answer = unsafe {
            JSObjectCallAsFunction(
                self.0,
                function,
                ptr::null(),
                args.len(),
                args.as_ptr(),
                &mut thrown,
            )
        };
        if thrown.is_null() {
            Ok(answer)
        } else {
            Err(thrown)
        }
    }
}

/// What [`GLUE`] makes, in its order. All that answer a number answer how many
/// bytes of the tape were copied.
struct Glue {
    take: *const Value,
    update: *const Value,
    run: *const Value,
    post: *const Value,
    read: *const Value,
    is_spent: *const Value,
    answer: *const Value,
    /// Whether they ended before the script had used up what it may.
    jobs: *const Value,
    tell: *const Value,
}

struct State {
    host: Host,
    /// Why a call of the script was refused.
    refused: Option<Refused>,
}

struct Shared {
    /// First, to be dropped before what it has the address of.
    engine: Engine,
    glue: Glue,
    /// What is copied out of the script's memory, or into it. It is never made
    /// longer, as the engine has its address.
    copied: Vec<Cell<u32>>,
    /// Borrowed only while the script does not run.
    state: RefCell<State>,
    /// What the engine threw at the player while it did what the script asked
    /// for, or null. A script that left no stack has it do so.
    thrown: Cell<*const Value>,
}

/// The script's memory, by way of what is copied.
impl Memory for Shared {
    fn read<'a>(&'a self, at: u32, len: u32, scratch: &'a mut Vec<u32>) -> Option<&'a [u8]> {
        let at = at.checked_add(mailbox::SIZE)?;
        let end = at.checked_add(len)?;
        scratch.clear();
        for from in (at..end).step_by(TAPE_LEN as usize) {
            let len = (end - from).min(TAPE_LEN);
            let args = [self.engine.number(from), self.engine.number(len)];
            let is_there = self.call_back(self.glue.read, &args)?;
            // SAFETY: the context is alive, and the value is its.
            if !unsafe { JSValueToBoolean(self.engine.0, is_there) } {
                return None;
            }
            let words = &self.copied[..len.div_ceil(4) as usize];
            scratch.extend(words.iter().map(Cell::get));
        }
        // SAFETY: any four bytes are bytes.
        let (_, bytes, _) = unsafe { scratch.align_to::<u8>() };

        bytes.get(..len as usize)
    }
}

impl Shared {
    /// Calls a function of the glue for what the script asked for.
    fn call_back(&self, function: *const Value, args: &[*const Value]) -> Option<*const Value> {
        let thrown = match self.engine.call(function, args) {
            Ok(answer) => return Some(answer),
            Err(thrown) => thrown,
        };
        // SAFETY: the context is alive, and the value is its. It is protected
        // until the context is released: the engine does not look for it here.
        unsafe { JSValueProtect(self.engine.0, thrown) };
        self.thrown.set(thrown);

        None
    }

    /// Writes bytes, of which there are no more than `copied` has, at `at` of all the memory.
    fn write(&self, at: u32, bytes: &[u8]) -> Result<(), Refused> {
        for (to, bytes) in self.copied.iter().zip(bytes.chunks(4)) {
            let mut word = [0; 4];
            word[..bytes.len()].copy_from_slice(bytes);
            to.set(u32::from_ne_bytes(word));
        }
        let args = [at, bytes.len() as u32].map(|arg| self.engine.number(arg));
        let is_written = self.call_back(self.glue.tell, &args).ok_or(OUTSIDE)?;
        // SAFETY: the context is alive, and the value is its.
        if unsafe { JSValueToBoolean(self.engine.0, is_written) } {
            Ok(())
        } else {
            Err(OUTSIDE)
        }
    }

    /// Why a script is stopped of which a call was refused.
    fn stopped(&self, why: Refused) -> ScriptError {
        let thrown = self.thrown.replace(ptr::null());
        if why == SPENT {
            ScriptError::OutOfFuel
        } else if thrown.is_null() {
            ScriptError::Refused(why)
        } else {
            ScriptError::Trap(self.engine.said(thrown))
        }
    }

    /// Does the `len` bytes of the tape that were copied, and answers the last call.
    fn replay(&self, len: u32) -> Result<u32, Refused> {
        let host = &mut self.state.borrow_mut().host;
        let words = &self.copied[..len.min(TAPE_LEN).div_ceil(4) as usize];
        // SAFETY: the bytes are those of `words`. Nothing writes them while they
        // are read: only the engine does, and `replay` does not call it.
        let tape = unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), size_of_val(words)) };
        let answer = match host.replay(tape)? {
            Some(far) => host.far(&far, self)?,
            None => Answer::default(),
        };
        if let Some(ids) = host.ids()? {
            for (to, id) in self.copied.iter().zip(ids) {
                to.set(*id);
            }
            let count = self.engine.number(ids.len() as u32);
            self.call_back(self.glue.post, &[count]).ok_or(NO_IDS)?;
        }
        if let Some(copy) = &answer.copy {
            let bytes = host.copied(copy)?;
            let at = copy.at.checked_add(mailbox::SIZE).ok_or(OUTSIDE)?;
            if at.checked_add(bytes.len() as u32).is_none() {
                return Err(OUTSIDE);
            }
            let most = size_of_val(self.copied.as_slice());
            for (at, bytes) in (at..).step_by(most).zip(bytes.chunks(most)) {
                self.write(at, bytes)?;
            }
        }
        if let Some(words) = answer.words {
            for (to, number) in self.copied.iter().zip(words) {
                to.set(number);
            }
            let count = self.engine.number(words.len() as u32);
            self.call_back(self.glue.answer, &[count])
                .ok_or(NO_ANSWER)?;
        }
        if answer.jobs > 0 {
            let count = self.engine.number(answer.jobs);
            let ended = self.call_back(self.glue.jobs, &[count]).ok_or(NO_JOBS)?;
            // SAFETY: the context is alive, and the value is its.
            if !unsafe { JSValueToBoolean(self.engine.0, ended) } {
                return Err(SPENT);
            }
        }

        Ok(answer.number)
    }

    /// Has `run` call the script, and does what it asked for.
    fn enter(
        &self,
        run: impl FnOnce(&Engine, &Glue) -> Result<*const Value, *const Value>,
    ) -> Result<(), ScriptError> {
        // What the script throws is answered by `run`, so this is always undone.
        let before = RUNNING.replace(&raw const *self);
        let ran = run(&self.engine, &self.glue);
        RUNNING.set(before);

        if let Some(why) = self.state.borrow_mut().refused.take() {
            return Err(self.stopped(why));
        }
        match ran {
            Ok(len) => {
                // SAFETY: the context is alive, and the value is its.
                let len = unsafe { JSValueToNumber(self.engine.0, len, ptr::null_mut()) };
                let done = self.replay(len as u32);
                done.map(drop).map_err(|why| self.stopped(why))
            }
            Err(_) if self.is_spent() => Err(ScriptError::OutOfFuel),
            Err(thrown) => Err(ScriptError::Trap(self.engine.said(thrown))),
        }
    }

    fn is_spent(&self) -> bool {
        let is_spent = self.engine.call(self.glue.is_spent, &[]);
        // SAFETY: the context is alive, and the value is its.
        is_spent.is_ok_and(|is_spent| unsafe { JSValueToBoolean(self.engine.0, is_spent) })
    }
}

thread_local! {
    /// The script that runs, while one does.
    static RUNNING: Cell<*const Shared> = const { Cell::new(ptr::null()) };
}

/// What the one function a linked module imports calls, with how many bytes of
/// the tape were copied.
unsafe extern "C" fn flush(
    context: *const Context,
    _: *const Value,
    _: *const Value,
    count: usize,
    args: *const *const Value,
    thrown: *mut *const Value,
) -> *const Value {
    let shared = RUNNING.get();
    // SAFETY: the engine passes `count` values of a context that is alive.
    // `Shared::enter` set `shared`, and takes it back before that ends.
    unsafe {
        let zero = JSValueMakeNumber(context, 0.0);
        if shared.is_null() || count == 0 {
            return zero;
        }
        let len = JSValueToNumber(context, *args, ptr::null_mut()) as u32;
        match (*shared).replay(len) {
            Ok(answer) => JSValueMakeNumber(context, answer.into()),
            Err(why) => {
                (*shared).state.borrow_mut().refused = Some(why);
                // Thrown, it stops the script.
                *thrown = zero;
                zero
            }
        }
    }
}

pub(crate) struct Vm {
    /// In a box, as [`RUNNING`] names it.
    shared: Box<Shared>,
}

impl Vm {
    /// Compiles and instantiates a linked module. None of it has run.
    pub(crate) fn new(script: &Script, host: Host) -> Result<Self, ScriptError> {
        const NAMELESS: &str = "";

        let linked = &script.code;

        // SAFETY: it takes the default class.
        let engine = Engine(unsafe { JSGlobalContextCreate(ptr::null()) });
        let copied = vec![Cell::new(0_u32); TAPE_LEN.div_ceil(4) as usize];
        let uncompiled = |thrown| ScriptError::Compile(engine.said(thrown));
        // SAFETY: the bytes outlive what names them: `linked` is only read, and
        // only as the glue is made, and `copied` is kept as long as the context.
        let buffer = |bytes: *const c_void, len: usize| unsafe {
            JSObjectMakeArrayBufferWithBytesNoCopy(
                engine.0,
                bytes.cast_mut(),
                len,
                None,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        let evaluate = |script: &str| {
            let mut thrown = ptr::null();
            // SAFETY: the context is alive, and the rest may be null.
            let value = Engine::with_text(script, |script| unsafe {
                JSEvaluateScript(engine.0, script, ptr::null(), ptr::null(), 1, &mut thrown)
            });
            if thrown.is_null() {
                Ok(value)
            } else {
                Err(uncompiled(thrown))
            }
        };
        let places = format!(
            "({{ TAPE: {TAPE}, TAPE_END: {TAPE_END}, TAPE_LEN: {TAPE_LEN}, IDS: {IDS}, \
             IDS_LEN: {IDS_LEN}, ANSWER: {ANSWER}, FLUSH: {:?}, FUEL: {FUEL:?}, REFUEL: {REFUEL:?}, \
             UPDATE: {UPDATE:?}, MEMORY: {:?}, PLACE: {PLACE:?}, JOB: {JOB:?}, JOBS: {} }})",
            [FLUSH.0, FLUSH.1],
            MEMORY.1,
            script.jobs.map_or("null".into(), |jobs| format!("{jobs:?}")),
        );
        // SAFETY: the context is alive.
        let flush = Engine::with_text(NAMELESS, |name| unsafe {
            JSObjectMakeFunctionWithCallback(engine.0, name, flush)
        });
        let args = [
            buffer(linked.as_ptr().cast(), linked.len()),
            buffer(copied.as_ptr().cast(), size_of_val(copied.as_slice())),
            flush,
            evaluate(&places)?,
        ];
        let made = engine.call(evaluate(GLUE)?, &args).map_err(uncompiled)?;
        let [take, update, run, post, read, is_spent, answer, jobs, tell] =
            std::array::from_fn(|nth| {
                // SAFETY: the context is alive, and `made` is its. What is protected
                // is so until the context is released.
                unsafe {
                    let function =
                        JSObjectGetPropertyAtIndex(engine.0, made, nth as c_uint, ptr::null_mut());
                    JSValueProtect(engine.0, function);
                    function
                }
            });

        let glue = Glue {
            take,
            update,
            run,
            post,
            read,
            is_spent,
            answer,
            jobs,
            tell,
        };
        let state = RefCell::new(State {
            host,
            refused: None,
        });

        Ok(Self {
            shared: Box::new(Shared {
                engine,
                glue,
                copied,
                state,
                thrown: Cell::new(ptr::null()),
            }),
        })
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.shared.state.get_mut().host)
    }

    /// The number at an address of the script's.
    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let mut scratch = Vec::new();
        let read = self.shared.read(at, 4, &mut scratch).unwrap();
        u32::from_le_bytes(read.try_into().unwrap())
    }

    /// Does what is on the tape.
    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        self.shared
            .enter(|engine, glue| engine.call(glue.take, &[]))
    }

    /// Puts `words` at `at` of the mailbox.
    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        let Shared {
            engine,
            glue,
            copied,
            ..
        } = &*self.shared;
        for (to, word) in copied.iter().zip(words) {
            to.set(*word);
        }
        let args = [at, size_of_val(words) as u32].map(|arg| engine.number(arg));
        let told = engine.call(glue.tell, &args);

        told.map(drop)
            .map_err(|thrown| ScriptError::Trap(engine.said(thrown)))
    }

    /// Runs what is exported as `name`, if anything is, with at most `fuel`,
    /// and does what it asked for.
    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        self.shared.enter(|engine, glue| {
            // SAFETY: the context is alive.
            let name = Engine::with_text(name, |name| unsafe { JSValueMakeString(engine.0, name) });
            // Not in a `Vec`: the engine looks for what is in use on the stack.
            let mut values = [engine.number(0.0); 4];
            values[..2].copy_from_slice(&[name, engine.number(fuel)]);
            let len = 2 + args.len();
            for (value, arg) in values[2..].iter_mut().zip(args) {
                *value = engine.number(*arg);
            }

            engine.call(glue.run, &values[..len])
        })
    }

    /// Runs a frame.
    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        self.shared.enter(|engine, glue| {
            engine.call(glue.update, &[engine.number(delta), engine.number(fuel)])
        })
    }
}
