//! Links a script to the player: one pass over the module's bytes as it is
//! loaded, after which most of its calls cost what a few stores cost.
//!
//! - Its memory moves up by [`mailbox::SIZE`]. Only the constant offset of an
//!   access changes, so a moved access costs what it did, and no address the
//!   script can name is below.
//! - Every call is written on the mailbox's tape, with what is in its lists. The
//!   host does what is there when the script returns, or when it calls
//!   [`FLUSH`], the only function a linked module imports.
//! - A counter is charged ahead of the instructions it pays for, as neither
//!   browsers nor every native engine can stop a script that never returns.
//!
//! The module is untrusted. An instruction or a section that is not known here
//! is refused, and so is the index of anything the linker adds. Whether the
//! rest is valid is for the engine that compiles the result.

use std::ops::Range;
use std::sync::atomic::Ordering;

use rustc_hash::FxHashMap;

use super::check::{self, Reader, HEADER, MAX_MODULE};
use super::contract::{Call, Hook, How, Num, Param};
use super::contract::{FAR, FUNCTIONS, MISSING, OTHER_INPUT, ROOT, STOP};
use super::inputs::Kind;
use super::runtime::CHECKS_ACCESS;
use super::{mailbox, ScriptError};

/// The one function a linked module imports: does what is on the tape and
/// answers, as bits, for the last call on it.
pub(crate) const FLUSH: (&str, &str) = ("dotlottie", "flush");
/// The counter's export, an `i32` below 0 once the script has used it up.
pub(crate) const FUEL: &str = "dotlottie:fuel";
/// Sets the counter. An engine may have no way to set a global.
pub(crate) const REFUEL: &str = "dotlottie:refuel";
/// What the module names as its start function, for the host to call.
pub(crate) const START: &str = "dotlottie:start";
/// What a script exports as `_initialize`: its language's own setup.
pub(crate) const INITIALIZE: &str = "dotlottie:initialize";
/// The script's `init`, under a name that has no version in it.
pub(crate) const INIT: &str = "dotlottie:init";
/// Of a script that has jobs. What runs one job.
pub(crate) const JOB: &str = "dotlottie:job";
/// The script's stack pointer, which each thread has another of.
pub(crate) const STACK: &str = "dotlottie:stack";
/// Puts the script's data in the memory, once for all instances that have it.
pub(crate) const PLACE: &str = "dotlottie:place";
/// Of a script that has workers. What takes a message there.
pub(crate) const MESSAGE: &str = "dotlottie:message";
/// Its `cabi_realloc`, for the host to make room for the message.
pub(crate) const ROOM: &str = "dotlottie:room";
/// Where the memory is imported from, if it is.
#[cfg_attr(script_wamr, allow(dead_code))]
pub(crate) const MEMORY: (&str, &str) = ("dotlottie", "memory");
/// What a script may export its stack pointer as, if the linker cannot tell which it is.
const STACK_POINTER: &str = "__stack_pointer";
/// The most threads that run jobs, and how many pages of stack each has.
pub(crate) const MAX_LANES: u32 = 8;
const STACK_PAGES: u32 = 1;
/// The pages of all of those, which are the last of the memory of a script that has jobs.
///
/// The script is not told of them: an allocator takes all that `memory.size` says for its
/// own. As the memory grows they are at its new end, and where they were is zeros again. One
/// that goes past the end of its memory is there, and is stopped only after them.
const STACKS_PAGES: u32 = MAX_LANES * STACK_PAGES;
/// The bytes of it a job may set its stack pointer to. LLVM has a function that calls no
/// other use up to 128 more below that, and not say so.
const STACK_ROOM: u32 = (STACK_PAGES << 16) - 128;

/// Where the stacks are in a memory of `len` bytes, by the addresses the script knows.
#[cfg_attr(script_jsc, allow(dead_code))]
pub(crate) const fn stacks(len: usize) -> u32 {
    len as u32 - mailbox::SIZE - (STACKS_PAGES << 16)
}

/// Where the stack of the thread `index` starts, from which it goes down.
#[cfg_attr(script_jsc, allow(dead_code))]
pub(crate) const fn stack_top(stacks: u32, index: u32) -> u32 {
    stacks + (((index + 1) * STACK_PAGES) << 16)
}

/// What stopped a job that left its stack pointer at `stack`, if it is that it needed more
/// than there is from `top` on.
#[cfg_attr(script_jsc, allow(dead_code))]
pub(crate) fn stack_overflow(stack: u32, top: u32) -> Option<ScriptError> {
    ((stack as i32) < (top - STACK_ROOM) as i32).then(out_of_stack)
}

#[cfg_attr(script_jsc, allow(dead_code))]
pub(crate) fn out_of_stack() -> ScriptError {
    ScriptError::Trap("a job needs more than its 64 KiB of stack".into())
}

/// Where the instances of a script that has jobs have their one memory from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code, reason = "each engine has one way")]
pub(crate) enum Sharing {
    /// The first has it, and the engine gives it to the others.
    Lent,
    /// All import it.
    Imported { is_shared: bool },
}

/// A module that is linked.
pub(crate) struct Script {
    pub(crate) code: Vec<u8>,
    /// How many pages of memory it starts with and may have, if it has jobs.
    pub(crate) jobs: Option<[u32; 2]>,
    /// Whether it asks for any of what it is told of the device.
    pub(crate) has_device: bool,
    /// Whether it has anything to do with its inputs.
    pub(crate) has_inputs: bool,
    /// Whether it has workers.
    pub(crate) has_workers: bool,
    /// The functions it imports that this player does not have.
    pub(crate) missing: Vec<String>,
}

/// The nth of the globals a job is given as they were.
pub(crate) fn kept(nth: usize) -> String {
    format!("dotlottie:global:{nth}")
}
/// Takes the delta and what to set the counter to, and runs the script's
/// `update`: a frame is one call.
pub(crate) const UPDATE: &str = "dotlottie:update";

/// What the Component Model has a script export for the texts and lists it is given.
const REALLOC: &str = "cabi_realloc";

/// The most memory a script may grow to.
const MAX_PAGES: u32 = 4096;
const MAX_TABLE: u32 = 1 << 16;
/// How many locals of four bytes a function has, or as many as that of wider ones. WAMR takes
/// 32,765 with all that is on the stack, and Walrus 16,384 of any.
const MAX_LOCALS: u64 = 10_000;
/// How many instructions are paid for with one from the counter. A charge is rounded up: an
/// endless loop of nothing takes as long for each of its few as others do for many.
const INSTRUCTIONS_PAID: u32 = 32;
/// How many instructions one charge pays for, about.
const MAX_CHARGE: u32 = 256;
/// How many bytes of a list are paid for with one from the counter. It is more
/// than one so that no length is negative there.
const BYTES_PAID: u32 = 2;
/// Bytes a charge's amount has in the code: those of any `i32`.
const CHARGE_LEN: usize = 5;
/// What a call is charged over the instruction it is, in instructions.
const CALL_CHARGE: u32 = 8;
/// What one that is done at once takes from the counter, as leaving the script takes its
/// time. This and what follows is not in instructions, of which one pays for many.
const ASK_CHARGE: u32 = 384;
/// And one that is read from the mailbox: about what it is made of.
const PEEK_CHARGE: u32 = 48;
/// And growing memory, even by nothing: a browser makes it anew.
const GROW_CHARGE: u32 = 1024;
/// How many locals are paid for with one: each is set to 0 as its function is entered.
const LOCALS_PAID: u32 = 8;
/// How many bytes of code a byte of the script's may become.
const MAX_GROWTH: usize = 16;

mod op {
    pub(super) const UNREACHABLE: u8 = 0x00;
    pub(super) const BLOCK: u8 = 0x02;
    pub(super) const LOOP: u8 = 0x03;
    pub(super) const IF: u8 = 0x04;
    pub(super) const ELSE: u8 = 0x05;
    pub(super) const END: u8 = 0x0b;
    pub(super) const BR: u8 = 0x0c;
    pub(super) const BR_IF: u8 = 0x0d;
    pub(super) const BR_TABLE: u8 = 0x0e;
    pub(super) const RETURN: u8 = 0x0f;
    pub(super) const CALL: u8 = 0x10;
    pub(super) const CALL_INDIRECT: u8 = 0x11;
    pub(super) const DROP: u8 = 0x1a;
    pub(super) const SELECT: u8 = 0x1b;
    pub(super) const SELECT_TYPED: u8 = 0x1c;
    pub(super) const LOCAL_GET: u8 = 0x20;
    pub(super) const LOCAL_SET: u8 = 0x21;
    pub(super) const LOCAL_TEE: u8 = 0x22;
    pub(super) const GLOBAL_GET: u8 = 0x23;
    pub(super) const GLOBAL_SET: u8 = 0x24;
    pub(super) const TABLE_SET: u8 = 0x26;
    pub(super) const I32_LOAD: u8 = 0x28;
    pub(super) const I64_LOAD: u8 = 0x29;
    pub(super) const F32_LOAD: u8 = 0x2a;
    pub(super) const I32_STORE: u8 = 0x36;
    pub(super) const I64_STORE: u8 = 0x37;
    pub(super) const F32_STORE: u8 = 0x38;
    pub(super) const I64_STORE32: u8 = 0x3e;
    pub(super) const MEMORY_SIZE: u8 = 0x3f;
    pub(super) const MEMORY_GROW: u8 = 0x40;
    pub(super) const I32_CONST: u8 = 0x41;
    pub(super) const I64_CONST: u8 = 0x42;
    pub(super) const F32_CONST: u8 = 0x43;
    pub(super) const F64_CONST: u8 = 0x44;
    pub(super) const I32_EQZ: u8 = 0x45;
    pub(super) const I32_EQ: u8 = 0x46;
    pub(super) const I32_NE: u8 = 0x47;
    pub(super) const I32_LT_S: u8 = 0x48;
    pub(super) const I32_LT_U: u8 = 0x49;
    pub(super) const I32_GT_U: u8 = 0x4b;
    pub(super) const I32_GE_U: u8 = 0x4f;
    pub(super) const I64_GT_U: u8 = 0x56;
    pub(super) const I32_ADD: u8 = 0x6a;
    pub(super) const I32_SUB: u8 = 0x6b;
    pub(super) const I32_AND: u8 = 0x71;
    pub(super) const I32_OR: u8 = 0x72;
    pub(super) const I32_XOR: u8 = 0x73;
    pub(super) const I32_SHL: u8 = 0x74;
    pub(super) const I32_SHR_U: u8 = 0x76;
    pub(super) const I64_ADD: u8 = 0x7c;
    pub(super) const I64_SHL: u8 = 0x86;
    pub(super) const I64_EXTEND_I32_U: u8 = 0xad;
    pub(super) const F32_REINTERPRET_I32: u8 = 0xbe;
    /// The last of the numeric instructions, `i64.extend32_s`.
    pub(super) const I64_EXTEND32_S: u8 = 0xc4;
    pub(super) const REF_NULL: u8 = 0xd0;
    pub(super) const REF_IS_NULL: u8 = 0xd1;
    pub(super) const REF_FUNC: u8 = 0xd2;
    pub(super) const BULK: u8 = 0xfc;
    pub(super) const SIMD: u8 = 0xfd;
}

/// The number of `v128.const` after [`op::SIMD`].
const V128_CONST: u32 = 12;

mod section {
    pub(super) const CUSTOM: u8 = 0;
    pub(super) const TYPE: u8 = 1;
    pub(super) const IMPORT: u8 = 2;
    pub(super) const FUNCTION: u8 = 3;
    pub(super) const TABLE: u8 = 4;
    pub(super) const MEMORY: u8 = 5;
    pub(super) const GLOBAL: u8 = 6;
    pub(super) const EXPORT: u8 = 7;
    pub(super) const START: u8 = 8;
    pub(super) const ELEMENT: u8 = 9;
    pub(super) const DATA_COUNT: u8 = 12;
    pub(super) const CODE: u8 = 10;
    pub(super) const DATA: u8 = 11;
    /// The order they come in.
    pub(super) const ORDER: [u8; 12] = [
        TYPE, IMPORT, FUNCTION, TABLE, MEMORY, GLOBAL, EXPORT, START, ELEMENT, DATA_COUNT, CODE,
        DATA,
    ];
}

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;
const F32: u8 = 0x7d;
const F64: u8 = 0x7c;
const V128: u8 = 0x7b;
const FUNCREF: u8 = 0x70;
const FUNC_TYPE: u8 = 0x60;
const NO_RESULT: u8 = 0x40;

type Linked<T> = Result<T, ScriptError>;

fn refused<T>(why: &'static str) -> Linked<T> {
    Err(ScriptError::Unsupported(why))
}

#[inline(never)]
fn put(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

#[inline(never)]
fn put_signed(out: &mut Vec<u8>, mut value: i64) {
    while !(-0x40..0x40).contains(&value) {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8 & 0x7f);
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    put(out, name.len() as u32);
    out.extend(name.as_bytes());
}

fn put_section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    put(out, body.len() as u32);
    out.extend(body);
}

const fn type_of(num: Num) -> u8 {
    match num {
        Num::I32 => I32,
        Num::F32 => F32,
    }
}

/// A function's type, as the numbers it takes and answers.
#[derive(Clone, PartialEq)]
struct Signature {
    params: Vec<u8>,
    results: Vec<u8>,
}

impl Signature {
    fn is<'a>(&self, params: impl IntoIterator<Item = &'a Num>, result: Option<Num>) -> bool {
        self.params
            .iter()
            .copied()
            .eq(params.into_iter().copied().map(type_of))
            && self.results.iter().copied().eq(result.map(type_of))
    }
}

/// What the script imports as one of its functions.
#[derive(Clone, Copy)]
enum Import {
    /// The one of that index in [`FUNCTIONS`].
    Function(usize),
    /// One that this player does not have: which of [`Script::missing`].
    Missing(u32),
}

/// What the code is read against.
struct Module {
    /// The script's own globals. After them are the counter and, where accesses
    /// are checked, how many bytes of memory there are.
    globals: u32,
    imports: Vec<Import>,
    /// Bytes of code it may link to.
    most: usize,
    /// How many numbers each function of its own takes.
    params: Vec<u32>,
    /// Whether what it does is counted, so that it can be stopped.
    is_limited: bool,
    has_jobs: bool,
    has_workers: bool,
    /// Its stack pointer, if it has jobs and one.
    stack: Option<u32>,
    /// Its `cabi_realloc`, which makes room for what it is given.
    realloc: Option<u32>,
}

impl Module {
    /// The global after the script's and those every script is given: how low the stack
    /// pointer may be.
    const fn stack_limit(&self) -> u32 {
        self.globals + 1 + CHECKS_ACCESS as u32
    }

    /// The functions of the script, imported or its own. After them are those that the linker
    /// adds: [`REFUEL`], [`UPDATE`], what [`Body::refuse`] calls, [`PLACE`] and [`JOB`].
    const fn functions(&self) -> u32 {
        (self.imports.len() + self.params.len()) as u32
    }

    /// The functions that are its own.
    const fn own(&self) -> Range<u32> {
        self.imports.len() as u32..self.functions()
    }

    /// The pages of its memory that a script is not told of.
    const fn hidden_pages(&self) -> u32 {
        hidden_pages(self.has_jobs)
    }
}

const fn hidden_pages(has_jobs: bool) -> u32 {
    mailbox::PAGES + if has_jobs { STACKS_PAGES } else { 0 }
}

/// How much of the tape a call takes.
#[derive(Clone, Copy)]
enum Len {
    Is(u32),
    /// What is in this local.
    In(u32),
}

/// What is taken from the counter at one place.
struct Charge {
    /// Where in the code the amount goes, once it is known. None if nothing is counted.
    at: Option<usize>,
    /// How many instructions it pays for.
    count: u32,
    /// What it takes for what costs more than they do.
    more: u32,
}

/// A function as it is written anew.
struct Body<'m> {
    /// For every open block, the charge that pays for what is next in it. A
    /// block has that of the one around it, as it runs no more often, but for a
    /// loop. What follows a block has the one from before it.
    blocks: Vec<usize>,
    charges: Vec<Charge>,
    code: Vec<u8>,
    /// Types of the locals added after the function's own.
    added: Vec<u8>,
    /// Which added local is the nth of its type.
    local_of: FxHashMap<(u8, u32), u32>,
    locals: u32,
    module: &'m Module,
}

impl<'m> Body<'m> {
    /// One of a function with that many locals, of which the first are what it takes.
    fn new(module: &'m Module, locals: u32, len: usize) -> Self {
        Self {
            added: Vec::new(),
            blocks: vec![0],
            charges: Vec::new(),
            code: Vec::with_capacity(len),
            local_of: FxHashMap::default(),
            locals,
            module,
        }
    }

    /// Writes the function to `out`. Its own locals are in `groups`, as `declared` has them.
    fn finish(self, groups: u32, declared: &[u8], out: &mut Vec<u8>) {
        let mut head = Vec::new();
        put(&mut head, groups + self.added.len() as u32);
        head.extend(declared);
        for ty in self.added {
            head.extend([1, ty]);
        }
        put(out, (head.len() + self.code.len()) as u32);
        out.extend(head);
        out.extend(self.code);
    }

    /// Stops the script and has the player say why, see [`STOP`].
    #[cold]
    fn refuse(&mut self, why: u32) {
        self.constant(why);
        self.op(op::CALL, self.module.functions() + 2);
        self.emit(&[op::UNREACHABLE]);
    }

    #[inline(never)]
    fn local(&mut self, ty: u8, nth: u32) -> u32 {
        let (added, locals) = (&mut self.added, self.locals);

        *self.local_of.entry((ty, nth)).or_insert_with(|| {
            added.push(ty);
            locals + added.len() as u32 - 1
        })
    }

    // Those that follow are called from all over, and only as a script is loaded: they
    // are kept apart, so that it does not take a copy of each at every place.
    #[inline(never)]
    fn emit(&mut self, code: &[u8]) {
        self.code.extend_from_slice(code);
    }

    #[inline(never)]
    fn op(&mut self, code: u8, immediate: u32) {
        self.code.push(code);
        put(&mut self.code, immediate);
    }

    #[inline(never)]
    fn constant(&mut self, value: u32) {
        self.code.push(op::I32_CONST);
        put_signed(&mut self.code, i64::from(value as i32));
    }

    /// Stops the script if jobs run: see `close` in `host.rs`.
    #[cold]
    fn refuse_in_jobs(&mut self) {
        self.constant(0);
        self.access(op::I32_LOAD, 2, mailbox::TAPE_END);
        self.constant(u32::MAX);
        self.emit(&[op::I32_EQ, op::IF, NO_RESULT, op::UNREACHABLE, op::END]);
    }

    /// Stops the script if it just set its stack pointer lower than a job may. Nothing was
    /// written there yet, and what it is set to says why it stopped. An address is never
    /// below 0, but what is left after a very large array may be.
    fn check_stack(&mut self, stack: u32) {
        self.op(op::GLOBAL_GET, stack);
        self.op(op::GLOBAL_GET, self.module.stack_limit());
        self.emit(&[op::I32_LT_S, op::IF, NO_RESULT, op::UNREACHABLE, op::END]);
    }

    /// A load or a store at `offset` past the address on the stack.
    #[inline(never)]
    fn access(&mut self, code: u8, align: u32, offset: u32) {
        self.op(code, align);
        put(&mut self.code, offset);
    }

    /// Stops the script unless the `width` bytes of an access are in the memory,
    /// for an engine that does not. On the stack is its address, and on that a
    /// value to store, of type `stored`.
    fn check_access(&mut self, offset: u32, width: u32, stored: Option<u8>) {
        if !CHECKS_ACCESS {
            return;
        }
        let at = self.local(I32, 1);
        let value = stored.map(|ty| self.local(ty, 0));
        if let Some(value) = value {
            self.op(op::LOCAL_SET, value);
        }
        self.op(op::LOCAL_TEE, at);
        // In 64 bits, where no sum of these wraps.
        self.emit(&[op::I64_EXTEND_I32_U, op::I64_CONST]);
        put_signed(&mut self.code, i64::from(offset) + i64::from(width));
        self.emit(&[op::I64_ADD]);
        self.op(op::GLOBAL_GET, self.module.globals + 1);
        self.emit(&[op::I64_GT_U, op::IF, NO_RESULT, op::UNREACHABLE, op::END]);
        self.op(op::LOCAL_GET, at);
        if let Some(value) = value {
            self.op(op::LOCAL_GET, value);
        }
    }

    fn stop_if_spent(&mut self) {
        self.op(op::GLOBAL_GET, self.module.globals);
        self.constant(0);
        self.emit(&[op::I32_LT_S, op::IF, NO_RESULT, op::UNREACHABLE, op::END]);
    }

    /// Has the player do what is on the tape. A browser cannot stop a script whose call was
    /// refused, see `flush` in `web.rs`: the counter is used up then, limit or not.
    fn call_player(&mut self, flush: u32) {
        self.op(op::CALL, flush);
        if cfg!(target_arch = "wasm32") {
            self.stop_if_spent();
        }
    }

    /// Takes the number on the stack from the counter.
    fn burn(&mut self) {
        if !self.module.is_limited {
            self.emit(&[op::DROP]);
            return;
        }
        let (fuel, spent) = (self.module.globals, self.local(I32, 0));
        self.op(op::LOCAL_SET, spent);
        self.op(op::GLOBAL_GET, fuel);
        self.op(op::LOCAL_GET, spent);
        self.emit(&[op::I32_SUB]);
        self.op(op::GLOBAL_SET, fuel);
        self.stop_if_spent();
    }

    /// Starts a charge here, for the block that is open.
    fn charge(&mut self) {
        let at = self.module.is_limited.then(|| {
            let fuel = self.module.globals;
            self.op(op::GLOBAL_GET, fuel);
            self.emit(&[op::I32_CONST]);
            let at = self.code.len();
            self.emit(&[0; CHARGE_LEN]);
            self.emit(&[op::I32_SUB]);
            self.op(op::GLOBAL_SET, fuel);
            self.stop_if_spent();

            at
        });
        if let Some(block) = self.blocks.last_mut() {
            *block = self.charges.len();
        }
        self.charges.push(Charge {
            at,
            count: 0,
            more: 0,
        });
    }

    /// Has the open block's charge pay for `count` more instructions.
    fn pay(&mut self, count: u32) {
        if let Some(&charge) = self.blocks.last() {
            self.charges[charge].count += count;
        }
    }

    /// Has it take `more` from the counter.
    fn pay_over(&mut self, more: u32) {
        if let Some(&charge) = self.blocks.last() {
            self.charges[charge].more += more;
        }
    }

    /// Writes how much each charge is.
    fn settle(&mut self) {
        for charge in &self.charges {
            let Some(at) = charge.at else { continue };
            let count = charge.count.div_ceil(INSTRUCTIONS_PAID) + charge.more;
            for (nth, byte) in self.code[at..][..CHARGE_LEN].iter_mut().enumerate() {
                let more = u8::from(nth + 1 < CHARGE_LEN) << 7;
                *byte = (count >> (7 * nth)) as u8 & 0x7f | more;
            }
        }
    }

    /// Moves an address passed to a bulk instruction. One that moving would
    /// wrap is out of bounds, and stays so.
    fn move_address(&mut self) {
        let at = self.local(I32, 0);
        self.op(op::LOCAL_SET, at);
        self.constant(u32::MAX);
        self.op(op::LOCAL_GET, at);
        self.constant(mailbox::SIZE);
        self.emit(&[op::I32_ADD]);
        self.op(op::LOCAL_GET, at);
        self.constant(mailbox::SIZE.wrapping_neg());
        self.emit(&[op::I32_GE_U, op::SELECT]);
    }

    /// Moves the address `under` numbers down the stack.
    fn move_address_under(&mut self, under: u32) {
        for nth in 1..=under {
            let kept = self.local(I32, nth);
            self.op(op::LOCAL_SET, kept);
        }
        self.move_address();
        for nth in (1..=under).rev() {
            let kept = self.local(I32, nth);
            self.op(op::LOCAL_GET, kept);
        }
    }

    /// An instruction of the `0xfc` prefix. `raw` is the whole of it.
    fn bulk(&mut self, raw: &[u8], immediates: &mut Reader<'_>) -> Linked<()> {
        let code = immediates.u32()?;
        // The length is on top of the stack for every one that has any.
        if matches!(code, 8 | 10..=12 | 14 | 15 | 17) {
            let len = self.local(I32, 1);
            self.op(op::LOCAL_TEE, len);
            self.op(op::LOCAL_GET, len);
            self.constant(BYTES_PAID.ilog2());
            self.emit(&[op::I32_SHR_U]);
            self.burn();
        }
        // `memory.init`, `memory.copy`, `memory.fill`.
        if matches!(code, 8 | 10 | 11) {
            let first = if code == 11 { 0 } else { immediates.u32()? };
            if immediates.u32()? != 0 || (code == 10 && first != 0) {
                return refused("more than one memory");
            }
            if code == 10 {
                self.move_address_under(1);
            }
            self.move_address_under(2);
        }
        self.emit(raw);

        Ok(())
    }

    /// Puts what `index` of the contract does in place of a call to `flush`,
    /// which every import of the linked module is.
    fn call(&mut self, flush: u32, index: usize) {
        let function = &FUNCTIONS[index];
        match function.how {
            How::Same => return,
            How::Root => return self.constant(ROOT),
            How::Ask | How::Copy | How::Take => self.pay_over(ASK_CHARGE),
            How::Peek => self.pay_over(PEEK_CHARGE),
            How::Tape | How::New | How::Get | How::Changed | How::Set => {}
        }
        // The first local of numbers is what `burn` and `move_address` use.
        let args: Vec<(u8, u32)> = (1..)
            .zip(function.params.iter().flat_map(|param| param.flat()))
            .map(|(nth, num)| match num {
                Num::I32 => (op::I32_STORE, self.local(I32, nth)),
                Num::F32 => (op::F32_STORE, self.local(F32, nth)),
            })
            .collect();
        let after = args.len() as u32 + 1;
        let end = self.local(I32, after);
        for (_, arg) in args.iter().rev() {
            self.op(op::LOCAL_SET, *arg);
        }
        let len = function.record_len() as u32;
        if function.how == How::Set {
            // It has it at once. What is last is the value, or how long that is.
            let (store, value) = args[args.len() - 1];
            self.input_at(index, args[0].1);
            self.op(op::LOCAL_GET, value);
            self.access(store, 2, mailbox::TABLE);
        }

        match function.how {
            How::New => {
                let left = self.local(I32, after + 1);
                // With no id left, the host gives more.
                self.constant(0);
                self.access(op::I32_LOAD, 2, mailbox::IDS_LEN);
                self.emit(&[op::I32_EQZ, op::IF, NO_RESULT]);
                self.call_player(flush);
                self.emit(&[op::DROP, op::END]);
                self.record(flush, index as u32, &args, Len::Is(len), end);
                self.take_id(left);
                self.op(op::LOCAL_GET, end);
                self.op(op::LOCAL_GET, left);
                self.access(op::I32_STORE, 2, mailbox::TAPE + len - 4);
                self.op(op::LOCAL_GET, left);
            }
            How::Ask => {
                // A list is where it is, and the host reads it there. It refuses one
                // that is long, so reading it is paid for as a part of asking.
                let len = 4 * (1 + args.len() as u32);
                self.record(flush, index as u32 | FAR, &args, Len::Is(len), end);
                self.call_player(flush);
                match function.result {
                    Some(Num::I32) => {}
                    Some(Num::F32) => self.emit(&[op::F32_REINTERPRET_I32]),
                    None => {
                        self.emit(&[op::DROP]);
                        self.take_answer(function.params, &args, end);
                    }
                }
            }
            How::Peek => {
                let is_there = self.local(I32, after + 1);
                self.peek(index, &args, [end, is_there]);
            }
            How::Get => {
                let is_float = function.result == Some(Num::F32);
                self.input_at(index, args[0].1);
                let load = if is_float { op::F32_LOAD } else { op::I32_LOAD };
                self.access(load, 2, mailbox::TABLE);
            }
            How::Changed => {
                self.input_at(index, args[0].1);
                self.access(op::I32_LOAD, 2, mailbox::TABLE + 4);
            }
            How::Copy => self.copy_input(flush, index, &args, end),
            How::Take => self.take_message(flush, index, &args, end),
            _ if function.params.iter().any(|param| param.flat().len() == 2) => {
                self.call_with_lists(flush, index, &args, end);
            }
            _ => self.record(flush, index as u32, &args, Len::Is(len), end),
        }
    }

    /// Puts on the stack where an input is, past the start of the table. It stops the script
    /// if the id is not one that `find` gave for the kind that `index` of the contract is for.
    fn input_at(&mut self, index: usize, input: u32) {
        let kind = match Call::of(index as u32) {
            Some(Call::InputsNumber | Call::InputsSetNumber) => Some(Kind::Number),
            Some(Call::InputsBoolean | Call::InputsSetBoolean) => Some(Kind::Boolean),
            Some(Call::InputsColor | Call::InputsSetColor) => Some(Kind::Color),
            Some(Call::InputsChoice | Call::InputsSetChoice) => Some(Kind::Choice),
            Some(Call::InputsText | Call::InputsSetText) => Some(Kind::Text),
            Some(Call::InputsNumbers | Call::InputsSetNumbers) => Some(Kind::Numbers),
            Some(Call::InputsFired) => Some(Kind::Trigger),
            _ => None,
        };
        let number = self.local(I32, 0);
        self.op(op::LOCAL_GET, input);
        // What is left of an id of that kind is its number. Of any kind, the lowest of those
        // is taken, and there may be as many more as there are others.
        let numbers = match kind {
            Some(kind) => {
                self.constant(kind.tag());
                self.emit(&[op::I32_XOR]);
                mailbox::MAX_INPUTS
            }
            None => {
                self.constant(Kind::Number.tag());
                self.emit(&[op::I32_SUB]);
                Kind::Numbers.tag() + mailbox::MAX_INPUTS - Kind::Number.tag()
            }
        };
        self.op(op::LOCAL_TEE, number);
        self.constant(numbers);
        self.emit(&[op::I32_GE_U, op::IF, NO_RESULT]);
        self.refuse(OTHER_INPUT);
        self.emit(&[op::END]);
        self.op(op::LOCAL_GET, number);
        if kind.is_none() {
            self.constant(mailbox::MAX_INPUTS - 1);
            self.emit(&[op::I32_AND]);
        }
        self.constant(mailbox::INPUT_LEN.ilog2());
        self.emit(&[op::I32_SHL]);
    }

    /// Has the script make room for the text or the list that an input is, the host copy
    /// it there, and where that is and how long put where the script wants it.
    ///
    /// `args` are the input and that place. After them the locals are free.
    fn copy_input(&mut self, flush: u32, index: usize, args: &[(u8, u32)], end: u32) {
        let after = args.len() as u32 + 2;
        let [at, count, to] = [0, 1, 2].map(|nth| self.local(I32, after + nth));
        let shift = if FUNCTIONS[index].name == "numbers" {
            2
        } else {
            0
        };
        if self.module.has_jobs {
            self.refuse_in_jobs();
        }
        self.input_at(index, args[0].1);
        self.access(op::I32_LOAD, 2, mailbox::TABLE);
        self.op(op::LOCAL_SET, count);
        self.make_room(at, count, shift);

        self.ask_with(flush, index, [args[0].1, at, count, args[1].1], end);
        self.emit(&[op::DROP]);
        self.passed(end, 2, [at, count, to]);
        for (offset, local) in [(0, at), (4, count)] {
            self.op(op::LOCAL_GET, to);
            self.op(op::LOCAL_GET, local);
            self.check_access(mailbox::SIZE + offset, 4, Some(I32));
            self.access(op::I32_STORE, 2, mailbox::SIZE + offset);
        }
    }

    /// Has the script make room for `count` numbers of `1 << shift` bytes each, which it pays
    /// for, and puts where that is in the local `at`.
    fn make_room(&mut self, at: u32, count: u32, shift: u32) {
        self.op(op::LOCAL_GET, count);
        self.constant(shift);
        self.emit(&[op::I32_SHL]);
        self.constant(BYTES_PAID.ilog2());
        self.emit(&[op::I32_SHR_U]);
        self.burn();
        // Of nothing that was there, aligned as it has to be, as many bytes.
        self.constant(0);
        self.constant(0);
        self.constant(1 << shift);
        self.op(op::LOCAL_GET, count);
        self.constant(shift);
        self.emit(&[op::I32_SHL]);
        match self.module.realloc {
            Some(realloc) => self.op(op::CALL, realloc),
            None => self.emit(&[op::UNREACHABLE]),
        }
        self.op(op::LOCAL_SET, at);
    }

    /// Has the host do a call at once that is passed these locals, and leaves its answer on
    /// the stack. The call is at `end` of the tape then.
    fn ask_with(&mut self, flush: u32, index: usize, passed: [u32; 4], end: u32) {
        let passed = passed.map(|arg| (op::I32_STORE, arg));
        let len = 4 * (1 + passed.len() as u32);
        self.record(flush, index as u32 | FAR, &passed, Len::Is(len), end);
        self.call_player(flush);
    }

    /// Puts what a call was passed in locals, from its `first` number on: see
    /// [`Self::record`] for why it is read from the tape.
    fn passed<const N: usize>(&mut self, end: u32, first: u32, locals: [u32; N]) {
        for (nth, local) in (first..).zip(locals) {
            self.op(op::LOCAL_GET, end);
            self.access(op::I32_LOAD, 2, mailbox::TAPE + 4 * nth);
            self.op(op::LOCAL_SET, local);
        }
    }

    /// Asks how long what a worker answered is, if it did, and then does as
    /// [`Self::copy_input`]. If no worker did, the host is not asked.
    ///
    /// `args` are the worker and where the script wants it.
    fn take_message(&mut self, flush: u32, index: usize, args: &[(u8, u32)], end: u32) {
        let after = args.len() as u32 + 2;
        let [at, count, worker, to] = [0, 1, 2, 3].map(|nth| self.local(I32, after + nth));
        for (own, (_, arg)) in [worker, to].into_iter().zip(args) {
            self.op(op::LOCAL_GET, *arg);
            self.op(op::LOCAL_SET, own);
        }
        if self.module.has_jobs {
            self.refuse_in_jobs();
        }
        // None, until there is one.
        self.op(op::LOCAL_GET, to);
        self.constant(0);
        self.check_access(mailbox::SIZE, 12, Some(I32));
        self.access(op::I32_STORE, 2, mailbox::SIZE);
        self.constant(0);
        self.access(op::I32_LOAD, 2, mailbox::ANSWERED);
        self.emit(&[op::IF, NO_RESULT]);
        // Nowhere to put it: that asks how long it is, and is answered one more.
        self.constant(u32::MAX);
        self.op(op::LOCAL_SET, at);
        self.ask_with(flush, index, [worker, at, at, to], end);
        self.op(op::LOCAL_SET, count);
        self.passed(end, 1, [worker]);
        self.passed(end, 4, [to]);
        self.op(op::LOCAL_GET, count);
        self.emit(&[op::IF, NO_RESULT]);
        self.op(op::LOCAL_GET, count);
        self.constant(1);
        self.emit(&[op::I32_SUB]);
        self.op(op::LOCAL_SET, count);
        self.make_room(at, count, 0);
        self.ask_with(flush, index, [worker, at, count, to], end);
        self.emit(&[op::DROP]);
        self.passed(end, 2, [at, count, to]);
        self.constant(1);
        self.op(op::LOCAL_SET, worker);
        for (offset, local) in [(0, worker), (4, at), (8, count)] {
            self.op(op::LOCAL_GET, to);
            self.op(op::LOCAL_GET, local);
            self.check_access(mailbox::SIZE + offset, 4, Some(I32));
            self.access(op::I32_STORE, 2, mailbox::SIZE + offset);
        }
        self.emit(&[op::END, op::END]);
    }

    /// Copies what the script was told of the device to where it wants that, which is the
    /// last of `args`: an event, if the first is its index, or else what of the canvas
    /// `index` of the contract asks for.
    fn peek(&mut self, index: usize, args: &[(u8, u32)], [from, is_there]: [u32; 2]) {
        match *args {
            [(_, to)] => {
                let (at, len) = if index == Call::DeviceCanvasSize as usize {
                    (mailbox::CANVAS_SIZE, 8)
                } else {
                    (mailbox::VIEWPORT, 16)
                };
                self.op(op::LOCAL_GET, to);
                self.check_access(mailbox::SIZE, len, None);
                self.op(op::LOCAL_SET, to);
                self.constant(0);
                self.op(op::LOCAL_SET, from);
                self.copy([from, at], [to, mailbox::SIZE], len);
            }
            [(_, nth), (_, to)] => {
                self.op(op::LOCAL_GET, nth);
                self.constant(0);
                self.access(op::I32_LOAD, 2, mailbox::DEVICE);
                self.emit(&[op::I32_LT_U]);
                self.op(op::LOCAL_SET, is_there);
                self.op(op::LOCAL_GET, nth);
                self.constant(mailbox::EVENT_SHIFT);
                self.emit(&[op::I32_SHL]);
                self.op(op::LOCAL_SET, from);
                // An `option` is whether there is any, and then what. `nth` is gone after
                // this, as `check_access` uses it.
                self.op(op::LOCAL_GET, to);
                self.op(op::LOCAL_GET, is_there);
                self.check_access(mailbox::SIZE, 4 + mailbox::EVENT_LEN, Some(I32));
                self.access(op::I32_STORE, 2, mailbox::SIZE);
                self.op(op::LOCAL_GET, is_there);
                self.emit(&[op::IF, NO_RESULT]);
                let some = mailbox::SIZE + 4;
                self.copy([from, mailbox::EVENTS], [to, some], mailbox::EVENT_LEN);
                self.emit(&[op::END]);
            }
            _ => {}
        }
    }

    /// Copies `len` bytes, a multiple of 8. Each place is in a local, and how much is
    /// added to it.
    fn copy(&mut self, from: [u32; 2], to: [u32; 2], len: u32) {
        for at in (0..len).step_by(8) {
            self.op(op::LOCAL_GET, to[0]);
            self.op(op::LOCAL_GET, from[0]);
            self.access(op::I64_LOAD, 2, from[1] + at);
            self.access(op::I64_STORE, 2, to[1] + at);
        }
    }

    /// Writes a call on the tape: what it is, then `args`. `len` is what is
    /// taken of the tape, from `end` on, which is where the call then is.
    ///
    /// WAMR is patched to do this at once, with the locals of `args` left as they
    /// were before. After it they are not to be read; `end` is.
    fn record(&mut self, flush: u32, index: u32, args: &[(u8, u32)], len: Len, end: u32) {
        self.constant(0);
        self.access(op::I32_LOAD, 2, mailbox::TAPE_END);
        self.op(op::LOCAL_TEE, end);
        match len {
            Len::Is(len) => self.constant(mailbox::TAPE_LEN - len),
            Len::In(len) => {
                self.constant(mailbox::TAPE_LEN);
                self.op(op::LOCAL_GET, len);
                self.emit(&[op::I32_SUB]);
            }
        }
        self.emit(&[op::I32_GT_U, op::IF, NO_RESULT]);
        self.call_player(flush);
        self.emit(&[op::DROP]);
        self.constant(0);
        self.op(op::LOCAL_SET, end);
        self.emit(&[op::END]);

        self.op(op::LOCAL_GET, end);
        self.constant(index);
        self.access(op::I32_STORE, 2, mailbox::TAPE);
        for (at, (store, arg)) in (mailbox::TAPE + 4..).step_by(4).zip(args) {
            self.op(op::LOCAL_GET, end);
            self.op(op::LOCAL_GET, *arg);
            self.access(*store, 2, at);
        }
        self.constant(0);
        self.op(op::LOCAL_GET, end);
        match len {
            Len::Is(len) => self.constant(len),
            Len::In(len) => self.op(op::LOCAL_GET, len),
        }
        self.emit(&[op::I32_ADD]);
        self.access(op::I32_STORE, 2, mailbox::TAPE_END);
    }

    /// Copies what the host answered to where the script wants it, if the function
    /// is one that has it do so.
    ///
    /// Where that is comes last on the tape, at `end` of which the call was written:
    /// see [`Self::record`] for why it is read there.
    fn take_answer(&mut self, params: &[Param], args: &[(u8, u32)], end: u32) {
        let count = params.last().map_or(0, |param| param.answers());
        if count == 0 {
            return;
        }
        // Not in the first of `args`, as `check_access` uses that. After them and `end`
        // the locals are free.
        let to = &match args {
            [_, .., (_, last)] => *last,
            _ => self.local(I32, args.len() as u32 + 2),
        };
        self.op(op::LOCAL_GET, end);
        self.access(op::I32_LOAD, 2, mailbox::TAPE + 4 * args.len() as u32);
        self.op(op::LOCAL_SET, *to);
        for at in (0..4 * count.min(mailbox::MAX_ANSWER) as u32).step_by(4) {
            self.op(op::LOCAL_GET, *to);
            self.constant(0);
            self.access(op::I32_LOAD, 2, mailbox::ANSWER + at);
            self.check_access(mailbox::SIZE + at, 4, Some(I32));
            self.access(op::I32_STORE, 2, mailbox::SIZE + at);
        }
    }

    /// Takes the last id of the mailbox into `id`.
    fn take_id(&mut self, id: u32) {
        self.constant(0);
        self.constant(0);
        self.access(op::I32_LOAD, 2, mailbox::IDS_LEN);
        self.constant(1);
        self.emit(&[op::I32_SUB]);
        self.op(op::LOCAL_TEE, id);
        self.access(op::I32_STORE, 2, mailbox::IDS_LEN);
        self.op(op::LOCAL_GET, id);
        self.constant(2);
        self.emit(&[op::I32_SHL]);
        self.access(op::I32_LOAD, 2, mailbox::IDS);
        self.op(op::LOCAL_SET, id);
    }

    /// Writes a call that takes lists: with what is in them, or, if that does
    /// not fit a tape, with where they are, for the host to read at once.
    fn call_with_lists(&mut self, flush: u32, index: usize, args: &[(u8, u32)], end: u32) {
        let function = &FUNCTIONS[index];
        let fixed = function.record_len() as u32;
        let after = args.len() as u32 + 2;
        let [size, at] = [0, 1].map(|nth| self.local(I32, after + nth));
        // What is written of the arguments, and of the lists where they are, how
        // long, and by how much to shift that to have bytes.
        let (mut heads, mut lists) = (Vec::new(), Vec::new());
        let mut rest = args;
        for param in function.params {
            let (own, more) = rest.split_at(param.flat().len());
            rest = more;
            heads.push(own[own.len() - 1]);
            if let [(_, from), (_, len)] = *own {
                let shift = match param {
                    Param::Words => 2,
                    Param::Pairs => 3,
                    _ => 0,
                };
                lists.push((from, len, shift));
            }
        }

        self.constant(fixed);
        for (_, len, shift) in &lists {
            self.padded(*len, *shift);
            self.emit(&[op::I32_ADD]);
        }
        self.op(op::LOCAL_SET, size);
        // Wherever the lists go, the player has them to read.
        self.op(op::LOCAL_GET, size);
        self.constant(BYTES_PAID.ilog2());
        self.emit(&[op::I32_SHR_U]);
        self.burn();
        // One so long that `size` wrapped is found by its own length.
        self.op(op::LOCAL_GET, size);
        self.constant(mailbox::TAPE_LEN);
        self.emit(&[op::I32_GT_U]);
        for (_, len, shift) in &lists {
            self.op(op::LOCAL_GET, *len);
            self.constant(mailbox::TAPE_LEN >> shift);
            self.emit(&[op::I32_GT_U, op::I32_OR]);
        }

        self.emit(&[op::IF, NO_RESULT]);
        let far = 4 * (1 + args.len() as u32);
        self.record(flush, index as u32 | FAR, args, Len::Is(far), end);
        self.call_player(flush);
        self.emit(&[op::DROP, op::ELSE]);

        self.record(flush, index as u32, &heads, Len::In(size), end);
        self.op(op::LOCAL_GET, end);
        self.constant(mailbox::TAPE + fixed);
        self.emit(&[op::I32_ADD]);
        self.op(op::LOCAL_SET, at);
        for (nth, (from, len, shift)) in lists.iter().enumerate() {
            self.op(op::LOCAL_GET, at);
            self.op(op::LOCAL_GET, *from);
            self.move_address();
            self.op(op::LOCAL_GET, *len);
            self.constant(*shift);
            self.emit(&[op::I32_SHL]);
            self.emit(&[op::BULK, 10, 0, 0]);
            if nth + 1 < lists.len() {
                self.op(op::LOCAL_GET, at);
                self.padded(*len, *shift);
                self.emit(&[op::I32_ADD]);
                self.op(op::LOCAL_SET, at);
            }
        }
        self.emit(&[op::END]);
    }

    /// The bytes a list of `len` has on the tape.
    fn padded(&mut self, len: u32, shift: u32) {
        self.op(op::LOCAL_GET, len);
        if shift == 0 {
            self.constant(3);
            self.emit(&[op::I32_ADD]);
            self.constant(!3);
            self.emit(&[op::I32_AND]);
        } else {
            self.constant(shift);
            self.emit(&[op::I32_SHL]);
        }
    }

    /// Has what was the stacks of the jobs be zeros, as all is that a memory grows by. It had
    /// `before` pages, or is as it was if that is -1, and has `more` now.
    fn clear_stacks(&mut self, before: u32, more: u32) {
        self.constant(0);
        self.op(op::LOCAL_GET, more);
        self.op(op::LOCAL_GET, before);
        self.constant(u32::MAX);
        self.emit(&[op::I32_EQ, op::SELECT, op::IF, NO_RESULT]);
        self.op(op::LOCAL_GET, before);
        self.constant(STACKS_PAGES);
        self.emit(&[op::I32_SUB]);
        self.constant(16);
        self.emit(&[op::I32_SHL]);
        self.constant(0);
        self.constant(STACKS_PAGES << 16);
        self.emit(&[op::BULK, 11, 0, op::END]);
    }

    /// Reads one instruction of `code` and writes what takes its place.
    fn instruction(&mut self, code: &mut Reader<'_>) -> Linked<()> {
        let start = code.0;
        let instruction = code.byte()?;
        let mut immediates = Reader(code.0);
        skip(code, instruction)?;
        let left = code.0.len();
        let raw = &start[..start.len() - left];
        if self.charges[charge_of(&self.blocks)].count >= MAX_CHARGE {
            self.charge();
        }
        self.pay(1);

        match instruction {
            op::I32_LOAD..=op::I64_STORE32 => {
                let (align, offset) = moved(&mut immediates)?;
                let (width, stored) = access_of(instruction);
                self.check_access(offset, width, stored);
                self.access(instruction, align, offset);
            }
            op::MEMORY_SIZE => {
                self.emit(raw);
                self.constant(self.module.hidden_pages());
                self.emit(&[op::I32_SUB]);
            }
            op::MEMORY_GROW => {
                let (before, more) = (self.local(I32, 0), self.local(I32, 1));
                self.charge();
                self.pay_over(GROW_CHARGE);
                if self.module.has_jobs {
                    self.refuse_in_jobs();
                    self.op(op::LOCAL_TEE, more);
                }
                self.emit(raw);
                if CHECKS_ACCESS {
                    self.emit(&[op::MEMORY_SIZE, 0, op::I64_EXTEND_I32_U]);
                    self.emit(&[op::I64_CONST, 16, op::I64_SHL]);
                    self.op(op::GLOBAL_SET, self.module.globals + 1);
                }
                if self.module.has_jobs {
                    self.op(op::LOCAL_SET, before);
                    self.clear_stacks(before, more);
                    self.op(op::LOCAL_GET, before);
                }
                // It answers the pages there were, or -1.
                self.op(op::LOCAL_TEE, before);
                self.constant(self.module.hidden_pages());
                self.constant(0);
                self.op(op::LOCAL_GET, before);
                self.constant(u32::MAX);
                self.emit(&[op::I32_NE, op::SELECT, op::I32_SUB]);
            }
            op::BULK => self.bulk(raw, &mut immediates)?,
            op::SIMD => {
                let code = immediates.u32()?;
                if Vector::of(code)?.has_address() {
                    let (align, offset) = moved(&mut immediates)?;
                    let (width, stored) = vector_access_of(code);
                    self.check_access(offset, width, stored);
                    self.op(instruction, code);
                    put(&mut self.code, align);
                    put(&mut self.code, offset);
                    // The lane, when it is of one.
                    let lane = immediates.0.len() - left;
                    self.emit(immediates.bytes(lane)?);
                } else {
                    self.emit(raw);
                }
            }
            op::GLOBAL_GET | op::GLOBAL_SET => {
                let global = immediates.u32()?;
                if global >= self.module.globals {
                    return refused("a global it does not have");
                }
                self.emit(raw);
                if instruction == op::GLOBAL_SET && self.module.stack == Some(global) {
                    self.check_stack(global);
                }
            }
            op::LOCAL_GET | op::LOCAL_SET | op::LOCAL_TEE if immediates.u32()? >= self.locals => {
                return refused("a local it does not have");
            }
            op::REF_FUNC => {
                self.own_function(immediates.u32()?)?;
                self.emit(raw);
            }
            op::CALL => {
                self.pay(CALL_CHARGE);
                let function = immediates.u32()?;
                match self.module.imports.get(function as usize) {
                    Some(&Import::Function(index)) => self.call(function, index),
                    Some(&Import::Missing(nth)) => self.refuse(MISSING + nth),
                    None => {
                        self.own_function(function)?;
                        self.emit(raw);
                    }
                }
            }
            op::BLOCK | op::IF => {
                self.emit(raw);
                self.blocks.push(charge_of(&self.blocks));
            }
            op::LOOP => {
                self.emit(raw);
                self.blocks.push(charge_of(&self.blocks));
                self.charge();
            }
            op::ELSE => {
                self.emit(raw);
                self.blocks.pop();
                self.blocks.push(charge_of(&self.blocks));
            }
            op::END => {
                self.emit(raw);
                self.blocks.pop();
            }
            _ => self.emit(raw),
        }

        Ok(())
    }

    /// What the linker adds, the script has no name for.
    fn own_function(&self, function: u32) -> Linked<()> {
        own_function(function, &self.module.own())
    }
}

/// Checks that a function is one of the script's `own`. What it imports it may only call: there
/// is nothing for a table to have, as the linker puts the call itself in its place.
fn own_function(function: u32, own: &Range<u32>) -> Linked<()> {
    if function < own.start {
        return refused("an imported function that is not only called");
    }
    if function >= own.end {
        return refused("a function it does not have");
    }

    Ok(())
}

/// How many bytes a load or a store is of, and the type of what it stores.
fn access_of(instruction: u8) -> (u32, Option<u8>) {
    match instruction {
        0x2c | 0x2d | 0x30 | 0x31 => (1, None),
        0x2e | 0x2f | 0x32 | 0x33 => (2, None),
        0x28 | 0x2a | 0x34 | 0x35 => (4, None),
        0x36 => (4, Some(I32)),
        0x37 => (8, Some(I64)),
        0x38 => (4, Some(F32)),
        0x39 => (8, Some(F64)),
        0x3a => (1, Some(I32)),
        0x3b => (2, Some(I32)),
        0x3c => (1, Some(I64)),
        0x3d => (2, Some(I64)),
        0x3e => (4, Some(I64)),
        // `i64.load` and `f64.load`.
        _ => (8, None),
    }
}

/// The same of one with a vector, which is above the address also when it is of
/// one lane.
fn vector_access_of(code: u32) -> (u32, Option<u8>) {
    match code {
        0 => (16, None),
        11 => (16, Some(V128)),
        7 => (1, None),
        8 => (2, None),
        9 | 92 => (4, None),
        84..=91 => (1 << ((code - 84) % 4), Some(V128)),
        // Those that widen eight bytes, `v128.load64_splat` and `load64_zero`.
        _ => (8, None),
    }
}

/// The globals the linker adds, for a memory that starts with so many pages.
fn added_globals(pages: u32, has_stack: bool) -> Vec<u8> {
    let mut out = vec![I32, 1, op::I32_CONST, 0, op::END];
    if CHECKS_ACCESS {
        out.extend([I64, 1, op::I64_CONST]);
        put_signed(&mut out, i64::from(pages) << 16);
        out.push(op::END);
    }
    if has_stack {
        // None is lower: what runs outside of jobs has a stack of the script's making.
        out.extend([I32, 1, op::I32_CONST]);
        put_signed(&mut out, i32::MIN.into());
        out.push(op::END);
    }

    out
}

/// The charge of the innermost of `blocks`.
fn charge_of(blocks: &[usize]) -> usize {
    blocks.last().copied().unwrap_or_default()
}

/// Alignment and offset of an access, moved. One that moving would wrap is past
/// the end either way.
fn moved(immediates: &mut Reader<'_>) -> Linked<(u32, u32)> {
    let align = immediates.u32()?;
    if align >= 0x40 {
        return refused("more than one memory");
    }
    Ok((align, immediates.u32()?.saturating_add(mailbox::SIZE)))
}

/// Reads `count` types of values, each of one byte: what follows a longer one
/// would be read out of step with the engine.
fn types<'a>(code: &mut Reader<'a>, count: u32) -> Linked<&'a [u8]> {
    let types = code.bytes(count as usize)?;
    if types.iter().all(|ty| is_type(*ty)) {
        Ok(types)
    } else {
        refused("a type it may not: one of garbage collection, or `externref`")
    }
}

/// `i32`, `i64`, `f32`, `f64`, `v128` and `funcref`.
fn is_type(byte: u8) -> bool {
    matches!(byte, V128..=I32 | FUNCREF)
}

/// What follows the number of an instruction of the `0xfd` prefix.
#[derive(Clone, Copy)]
enum Vector {
    /// An address's alignment and offset.
    Address,
    /// Those, and a lane.
    AddressLane,
    /// Sixteen bytes: a constant, or the lanes of a shuffle.
    Constant,
    Lane,
    Numbers,
}

impl Vector {
    fn of(code: u32) -> Linked<Self> {
        match code {
            0..=11 | 92 | 93 => Ok(Self::Address),
            84..=91 => Ok(Self::AddressLane),
            12 | 13 => Ok(Self::Constant),
            21..=34 => Ok(Self::Lane),
            14..=255 => Ok(Self::Numbers),
            _ => refused("relaxed SIMD, which is not the same on every machine"),
        }
    }

    fn has_address(self) -> bool {
        matches!(self, Self::Address | Self::AddressLane)
    }
}

/// Reads past what follows an instruction's first byte.
fn skip(code: &mut Reader<'_>, instruction: u8) -> Linked<()> {
    match instruction {
        op::BLOCK | op::LOOP | op::IF => {
            // The index of a type, or a type, which is a number below 0.
            let ty = *code.0.first().ok_or(check::CUT)?;
            if ty & 0xc0 == 0x40 && ty != NO_RESULT {
                types(code, 1)?;
            } else {
                code.skip_number()?;
            }
        }
        op::I32_CONST | op::I64_CONST => code.skip_number()?,
        op::BR
        | op::BR_IF
        | op::CALL
        | op::LOCAL_GET..=op::TABLE_SET
        | op::MEMORY_SIZE
        | op::MEMORY_GROW
        | op::REF_FUNC => drop(code.u32()?),
        op::REF_NULL => drop(types(code, 1)?),
        op::BR_TABLE => {
            for _ in 0..=code.u32()? {
                code.u32()?;
            }
        }
        op::SELECT_TYPED => {
            let count = code.u32()?;
            types(code, count)?;
        }
        op::CALL_INDIRECT | op::I32_LOAD..=op::I64_STORE32 => {
            code.u32()?;
            code.u32()?;
        }
        op::F32_CONST => drop(code.bytes(4)?),
        op::F64_CONST => drop(code.bytes(8)?),
        op::BULK => {
            let numbers = match code.u32()? {
                0..=7 => 0,
                8 | 10 | 12 | 14 => 2,
                9 | 11 | 13 | 15..=17 => 1,
                _ => return refused("an instruction a script may not have"),
            };
            for _ in 0..numbers {
                code.u32()?;
            }
        }
        op::SIMD => {
            let vector = Vector::of(code.u32()?)?;
            if vector.has_address() {
                code.u32()?;
                code.u32()?;
            }
            code.bytes(match vector {
                Vector::Address | Vector::Numbers => 0,
                Vector::AddressLane | Vector::Lane => 1,
                Vector::Constant => 16,
            })?;
        }
        op::UNREACHABLE
        | 0x01
        | op::ELSE
        | op::END
        | op::RETURN
        | op::DROP
        | op::SELECT
        | op::I32_EQZ..=op::I64_EXTEND32_S
        | op::REF_IS_NULL => {}
        _ => return refused("an instruction a script may not have: threads, tail calls"),
    }

    Ok(())
}

/// The bodies of the module's functions, written anew, and those of
/// [`REFUEL`], [`UPDATE`], which calls `update`, and what [`Body::refuse`] calls. After them is
/// `place`, if there is one, and what runs `job` on a stack that has an end, if there is a
/// stack.
fn code(
    mut section: Reader<'_>,
    module: &Module,
    update: u32,
    place: Option<Vec<u8>>,
    job: Option<u32>,
) -> Linked<Vec<u8>> {
    let count = section.u32()?;
    if count as usize != module.params.len() {
        return refused("a function without a body");
    }
    let mut out = Vec::with_capacity(section.0.len() * 3 / 2);
    let stacked = module.stack.zip(job);
    let added = 3 + u32::from(place.is_some()) + u32::from(stacked.is_some());
    put(&mut out, count + added);
    for &params in &module.params {
        let len = section.u32()? as usize;
        let mut function = Reader(section.bytes(len)?);
        let groups = function.u32()?;
        let declared = function.0;
        let (mut locals, mut words) = (params, u64::from(params));
        for _ in 0..groups {
            let many = function.u32()?;
            locals = locals
                .checked_add(many)
                .ok_or(ScriptError::Malformed("too many locals"))?;
            let wide = match types(&mut function, 1)? {
                [V128] => 4,
                // A reference is an address of the device.
                [I64 | F64 | FUNCREF] => 2,
                _ => 1,
            };
            words += wide * u64::from(many);
        }
        if words > MAX_LOCALS {
            return refused("a function of so many locals");
        }
        let declared = &declared[..declared.len() - function.0.len()];

        let mut body = Body::new(module, locals, function.0.len() * 3 / 2);
        body.charge();
        // Every local is set to 0 as the function is entered.
        body.pay_over(locals / LOCALS_PAID);
        while !function.0.is_empty() {
            if body.blocks.is_empty() {
                return refused("code after a function's end");
            }
            body.instruction(&mut function)?;
            if out.len() + body.code.len() > module.most {
                return refused("code that links to far more than it is");
            }
        }
        body.settle();
        body.finish(groups, declared, &mut out);
    }
    for (fuel, called) in [(0, None), (1, Some(update))] {
        let mut body = vec![0, op::LOCAL_GET, fuel, op::GLOBAL_SET];
        put(&mut body, module.globals);
        if let Some(called) = called {
            body.extend([op::LOCAL_GET, 0, op::CALL]);
            put(&mut body, called);
        }
        body.push(op::END);
        put(&mut out, body.len() as u32);
        out.extend(body);
    }
    let mut refusal = Body::new(module, 1, 64);
    // Every import of the linked module is `FLUSH`. With none, nothing calls this.
    if !module.imports.is_empty() {
        let end = refusal.local(I32, 0);
        refusal.record(0, STOP, &[(op::I32_STORE, 0)], Len::Is(8), end);
        refusal.call_player(0);
    }
    refusal.emit(&[op::UNREACHABLE, op::END]);
    refusal.finish(0, &[], &mut out);
    if let Some(place) = place {
        put(&mut out, place.len() as u32);
        out.extend(place);
    }
    if let Some((stack, job)) = stacked {
        let mut body = vec![0, op::GLOBAL_GET];
        put(&mut body, stack);
        body.push(op::I32_CONST);
        put_signed(&mut body, STACK_ROOM.into());
        body.extend([op::I32_SUB, op::GLOBAL_SET]);
        put(&mut body, module.stack_limit());
        body.extend([op::LOCAL_GET, 0, op::CALL]);
        put(&mut body, job);
        body.push(op::END);
        put(&mut out, body.len() as u32);
        out.extend(body);
    }

    Ok(out)
}

/// The segments of the module's data, moved with its memory. If they are to be placed
/// by a function, also what that does.
fn data(mut section: Reader<'_>, is_called: bool) -> Linked<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::with_capacity(section.0.len() + 16);
    let mut place = vec![0];
    let count = section.u32()?;
    put(&mut out, count);
    for nth in 0..count {
        let mut placed = None;
        match section.u32()? {
            0 => {
                let is_number = section.byte()? == op::I32_CONST;
                let at = section.i32()? as u32;
                if !is_number || section.byte()? != op::END {
                    return refused("data at an address that is not a number");
                }
                let at = at.saturating_add(mailbox::SIZE) as i32;
                if is_called {
                    out.push(1);
                    placed = Some(at);
                } else {
                    out.extend([0, op::I32_CONST]);
                    put_signed(&mut out, i64::from(at));
                    out.push(op::END);
                }
            }
            1 => out.push(1),
            _ => return refused("more than one memory"),
        }
        let len = section.u32()?;
        put(&mut out, len);
        out.extend(section.bytes(len as usize)?);
        if let Some(at) = placed {
            for number in [at, 0, len as i32] {
                place.push(op::I32_CONST);
                put_signed(&mut place, i64::from(number));
            }
            place.extend([op::BULK, 8]);
            put(&mut place, nth);
            place.push(0);
        }
    }
    place.push(op::END);

    Ok((out, place))
}

/// Reads what a global or an element starts as: one number, or one function of the script's
/// `own`. Not all engines have those that are computed.
fn constant(code: &mut Reader<'_>, own: &Range<u32>) -> Linked<()> {
    let instruction = code.byte()?;
    let mut immediates = Reader(code.0);
    skip(code, instruction)?;
    let is_plain = match instruction {
        op::I32_CONST | op::I64_CONST | op::F32_CONST | op::F64_CONST | op::REF_NULL => true,
        op::SIMD => immediates.u32()? == V128_CONST,
        op::REF_FUNC => {
            own_function(immediates.u32()?, own)?;
            true
        }
        _ => false,
    };
    if !is_plain || code.byte()? != op::END {
        return refused("a constant that is computed, which it may not");
    }

    Ok(())
}

/// Reads the elements of tables, which may name only functions of the script's `own`: through
/// a table it could call what the linker adds.
fn check_elements(mut section: Reader<'_>, own: &Range<u32>) -> Linked<()> {
    for _ in 0..section.u32()? {
        let kind = section.u32()?;
        if kind > 7 {
            return refused("elements of a kind that is not known");
        }
        let (is_placed, names_more, has_expressions) =
            (kind & 1 == 0, kind & 2 != 0, kind & 4 != 0);
        if is_placed {
            if names_more {
                section.u32()?;
            }
            constant(&mut section, own)?;
        }
        // A type, or that they are functions, which is 0.
        if kind & 3 != 0 && section.byte()? != if has_expressions { FUNCREF } else { 0 } {
            return refused("elements that are not functions");
        }
        for _ in 0..section.u32()? {
            if has_expressions {
                constant(&mut section, own)?;
            } else {
                own_function(section.u32()?, own)?;
            }
        }
    }

    Ok(())
}

/// A global of the script's that may change.
struct Changing {
    index: u32,
    ty: u8,
    /// What it starts as, if that is one plain `i32`.
    start: Option<i32>,
}

/// Reads the script's globals, which may start as a function. Answers those that change.
fn check_globals(mut section: Reader<'_>, own: &Range<u32>) -> Linked<Vec<Changing>> {
    let mut changing = Vec::new();
    for index in 0..section.u32()? {
        let ty = types(&mut section, 1)?[0];
        let changes = section.byte()? != 0;
        let mut start = Reader(section.0);
        constant(&mut section, own)?;
        if changes {
            let number = match start.byte()? {
                op::I32_CONST => Some(start.i32()?),
                _ => None,
            };
            let start = number.filter(|_| start.byte() == Ok(op::END));
            changing.push(Changing { index, ty, start });
        }
    }

    Ok(changing)
}

/// Which global is the stack pointer of a script that has jobs, if it has one: two threads
/// on one stack would write over each other.
///
/// No compiler says, unless told to export it. But each has a function make room in one way,
/// `global.get`, `i32.const`, `i32.sub`, whatever it optimizes: always by a multiple of 16,
/// from a start that is one too. Of those globals there has to be exactly one. A guess that
/// is wrong would give each thread another value of something else.
fn stack_pointer(
    mut exported: Reader<'_>,
    mut code: Reader<'_>,
    changing: &[Changing],
    globals: u32,
    pages: u32,
) -> Linked<Option<u32>> {
    for _ in 0..exported.u32()? {
        let (name, kind) = (exported.name()?, exported.byte()?);
        let index = exported.u32()?;
        if (name, kind) == (STACK_POINTER, check::GLOBAL) {
            return match changing.iter().find(|global| global.index == index) {
                Some(global) if global.ty == I32 => Ok(Some(index)),
                _ => refused("a stack pointer that is not a number"),
            };
        }
    }

    // Of each global, whether it is read, and whether it is made room with.
    let mut used = vec![[false; 2]; globals as usize];
    for _ in 0..code.u32()? {
        let len = code.u32()? as usize;
        let mut function = Reader(code.bytes(len)?);
        for _ in 0..function.u32()? {
            function.u32()?;
            types(&mut function, 1)?;
        }
        // The global whose value is on the stack, and whether what may be taken from it is
        // on top of that.
        let mut top = None;
        while !function.0.is_empty() {
            let instruction = function.byte()?;
            let mut immediates = Reader(function.0);
            skip(&mut function, instruction)?;
            top = match (instruction, top) {
                (op::GLOBAL_GET, _) => {
                    let global = immediates.u32()?;
                    let Some([is_read, _]) = used.get_mut(global as usize) else {
                        return refused("a global it does not have");
                    };
                    *is_read = true;
                    Some((global, false))
                }
                (op::LOCAL_TEE, Some((global, false))) => Some((global, false)),
                (op::I32_CONST, Some((global, false))) => {
                    let size = immediates.i32()?;
                    (size > 0 && size % 16 == 0).then_some((global, true))
                }
                (op::I32_SUB, Some((global, true))) => {
                    used[global as usize][1] = true;
                    None
                }
                _ => None,
            };
        }
    }
    let may_be = |global: &&Changing| {
        let is_within = |start| start > 0 && start % 16 == 0 && start as u32 <= pages << 16;
        used[global.index as usize][1] && global.start.is_some_and(is_within)
    };
    let mut found = changing
        .iter()
        .filter(|global| global.ty == I32)
        .filter(may_be);

    match (found.next(), found.next()) {
        (Some(global), None) => Ok(Some(global.index)),
        // One that nothing reads is no one's stack.
        (None, _)
            if !changing
                .iter()
                .any(|global| global.ty == I32 && used[global.index as usize][0]) =>
        {
            Ok(None)
        }
        _ => refused(
            "jobs, but not which global is its stack pointer: \
             link it with `--export=__stack_pointer`",
        ),
    }
}

/// How little and how much of a memory or a table there is, `most` at most.
fn limits(section: &mut Reader<'_>, most: u32) -> Linked<[u32; 2]> {
    let has_most = match section.byte()? {
        0 => false,
        1 => true,
        _ => return refused("a memory or a table that is shared or 64-bit"),
    };
    let least = section.u32()?;
    let most = if has_most {
        section.u32()?.min(most)
    } else {
        most
    };
    if least > most {
        return refused("more memory than it may");
    }

    Ok([least, most])
}

/// The sections of `wasm` in their order, without the custom ones.
fn sections(wasm: &[u8]) -> Linked<Vec<(u8, &[u8])>> {
    let mut module = Reader(wasm.get(HEADER..).ok_or(check::CUT)?);
    let mut order = section::ORDER.iter();
    let mut sections = Vec::new();
    while !module.0.is_empty() {
        let id = module.byte()?;
        let len = module.u32()? as usize;
        let body = module.bytes(len)?;
        if id == section::CUSTOM {
            continue;
        }
        if !order.any(|&next| next == id) {
            return refused("a section that is not known, or out of its order");
        }
        sections.push((id, body));
    }

    Ok(sections)
}

/// The export section: the memory, the linker's own, and the script's functions
/// by their number. Code may refer only to a function that something declares,
/// as an export does, but by some names an engine would run one, or go by an
/// address the linker moved.
///
/// Answers also which functions the script's `update` and `job` are.
fn exports(
    mut body: Reader<'_>,
    module: &Module,
    start: Option<u32>,
    changing: &[Changing],
    is: impl Fn(u32, &[Num], Option<Num>) -> bool,
) -> Linked<(Vec<u8>, u32, Option<u32>)> {
    let functions = module.functions();
    // How many there are, which is until the end of it.
    body.u32()?;
    let mut exported = Vec::new();
    let (mut initialize, mut init, mut update) = (None, None, None);
    let (mut job, mut message) = (None, None);
    while !body.0.is_empty() {
        let name = body.name()?;
        let kind = body.byte()?;
        let index = body.u32()?;
        match (kind, Hook::of(name)) {
            (check::FUNC, Some(hook)) if !is(index, hook.params(), None) => {
                return refused("a hook of another type than the contract's");
            }
            (check::FUNC, Some(Hook::Init)) => init = Some(index),
            (check::FUNC, Some(Hook::Update)) => update = Some(index),
            (check::FUNC, Some(Hook::Job)) => job = Some(index),
            (check::FUNC, Some(Hook::Message)) => message = Some(index),
            _ if [FUEL, REFUEL, START, INITIALIZE, INIT, UPDATE].contains(&name) => {
                return refused("an export named as the player's");
            }
            (check::FUNC, _) if index >= functions => {
                return refused("a function it does not have");
            }
            (check::GLOBAL, _) if index >= module.globals => {
                return refused("a global it does not have");
            }
            (check::FUNC, _) if name == "_initialize" => {
                if !is(index, &[], None) {
                    return refused("an initializer that takes or answers something");
                }
                initialize = Some(index);
            }
            _ => {}
        }
        let name = match kind {
            check::FUNC => exported.len().to_string(),
            check::MEMORY if name == "memory" => name.to_owned(),
            _ => continue,
        };
        exported.push((name, kind, index));
    }
    let added = [
        (FUEL, check::GLOBAL, Some(module.globals)),
        (REFUEL, check::FUNC, Some(functions)),
        (START, check::FUNC, start),
        (INITIALIZE, check::FUNC, initialize),
        (INIT, check::FUNC, init),
        (UPDATE, check::FUNC, Some(functions + 1)),
    ]
    .into_iter()
    .filter_map(|(name, kind, index)| Some((name.to_owned(), kind, index?)));
    exported.extend(added);
    if module.has_workers {
        let message = message.ok_or(ScriptError::MissingExport("inbox.message"))?;
        exported.push((MESSAGE.to_owned(), check::FUNC, message));
        exported.extend((module.realloc).map(|room| (ROOM.to_owned(), check::FUNC, room)));
    }
    if module.has_jobs {
        let job = job.ok_or(ScriptError::MissingExport("work.job"))?;
        let stacked = module.stack.map(|_| functions + 4);
        exported.push((JOB.to_owned(), check::FUNC, stacked.unwrap_or(job)));
        // Where only one instance runs any, it is not called.
        exported.push((PLACE.to_owned(), check::FUNC, functions + 3));
        exported.extend((module.stack).map(|at| (STACK.to_owned(), check::GLOBAL, at)));
        if changing
            .iter()
            .any(|global| ![I32, I64, F32, F64].contains(&global.ty))
        {
            return refused("jobs, and a global that is not a plain number");
        }
        let own = changing.iter().map(|global| global.index);
        let bytes = CHECKS_ACCESS.then_some(module.globals + 1);
        for (nth, at) in own.chain(bytes).enumerate() {
            exported.push((kept(nth), check::GLOBAL, at));
        }
    }
    let mut out = Vec::with_capacity(8 * exported.len() + 96);
    put(&mut out, exported.len() as u32);
    for (name, kind, index) in exported {
        put_name(&mut out, &name);
        out.push(kind);
        put(&mut out, index);
    }

    let update = update.ok_or(ScriptError::MissingExport("lifecycle.update"))?;
    Ok((out, update, job))
}

/// Links `wasm`, a module that passed [`check::check`], as if no other thread had jobs.
#[cfg(any(test, feature = "script-bench"))]
pub(crate) fn link(wasm: &[u8]) -> Linked<Vec<u8>> {
    let sharing = Sharing::Imported { is_shared: false };

    link_for(wasm, sharing).map(|script| script.code)
}

/// Links `wasm`, a module that passed [`check::check`].
pub(crate) fn link_for(wasm: &[u8], sharing: Sharing) -> Linked<Script> {
    let sections = sections(wasm)?;
    let body = |wanted: u8| {
        let found = sections.iter().find(|(id, _)| *id == wanted);
        Reader(found.map_or(&[0], |(_, body)| body))
    };

    let mut declared = body(section::TYPE);
    let mut signatures = Vec::new();
    for _ in 0..declared.u32()? {
        if declared.byte()? != FUNC_TYPE {
            return refused("a type that is not a function's");
        }
        let [params, results] = [(); 2].map(|()| {
            let count = declared.u32()?;
            types(&mut declared, count).map(<[u8]>::to_vec)
        });
        signatures.push(Signature {
            params: params?,
            results: results?,
        });
    }
    let signature = |ty: u32| {
        signatures
            .get(ty as usize)
            .ok_or(ScriptError::Malformed("an unknown type"))
    };

    let mut imported = body(section::IMPORT);
    let (mut imports, mut missing) = (Vec::new(), Vec::new());
    for _ in 0..imported.u32()? {
        let (from, name) = (imported.name()?, imported.name()?);
        let index = check::imported(from, name, imported.byte()?)?;
        let signature = signature(imported.u32()?)?;
        let Some(index) = index else {
            imports.push(Import::Missing(missing.len() as u32));
            missing.push(format!("{from}#{name}"));
            continue;
        };
        let function = &FUNCTIONS[index];
        if !signature.is(
            function.params.iter().flat_map(|param| param.flat()),
            function.result,
        ) {
            return refused("a function of the contract as another type");
        }
        imports.push(Import::Function(index));
    }

    let mut functions = body(section::FUNCTION);
    let mut function_types = Vec::new();
    for _ in 0..functions.u32()? {
        function_types.push(functions.u32()?);
    }
    let params: Vec<u32> = function_types
        .iter()
        .map(|&ty| Ok(signature(ty)?.params.len() as u32))
        .collect::<Linked<_>>()?;
    let has = |is: &dyn Fn(usize) -> bool| {
        let mut all = imports.iter();
        all.any(|import| matches!(import, Import::Function(index) if is(*index)))
    };
    let has_jobs = has(&|index| index == Call::JobsRun as usize);
    let has_device = has(&|index| FUNCTIONS[index].how == How::Peek);
    let has_inputs = has(&|index| FUNCTIONS[index].interface == "inputs");
    let has_workers = has(&|index| index == Call::WorkerNew as usize);
    let mut realloc = None;
    if has_workers || has(&|index| matches!(FUNCTIONS[index].how, How::Copy | How::Take)) {
        let mut exported = body(section::EXPORT);
        for _ in 0..exported.u32()? {
            let (name, kind) = (exported.name()?, exported.byte()?);
            let index = exported.u32()?;
            if (name, kind) == (REALLOC, check::FUNC) {
                realloc = Some(index);
            }
        }
        if realloc.is_none() {
            return Err(ScriptError::MissingExport(REALLOC));
        }
    }
    let own = imports.len() as u32..(imports.len() + params.len()) as u32;
    let changing = check_globals(body(section::GLOBAL), &own)?;
    let stack = if has_jobs {
        let mut memory = body(section::MEMORY);
        let pages = match memory.u32()? {
            0 => 0,
            _ => limits(&mut memory, MAX_PAGES)?[0],
        };
        let [exported, code] = [section::EXPORT, section::CODE].map(body);
        stack_pointer(
            exported,
            code,
            &changing,
            body(section::GLOBAL).u32()?,
            pages,
        )?
    } else {
        None
    };
    let module = Module {
        realloc,
        stack,
        globals: body(section::GLOBAL).u32()?,
        has_jobs,
        has_workers,
        imports,
        is_limited: super::IS_LIMITED.load(Ordering::Relaxed),
        most: (MAX_GROWTH * wasm.len() + (1 << 16)).min(4 * MAX_MODULE),
        params,
    };
    let is = |function: u32, params: &[Num], result: Option<Num>| {
        (function as usize)
            .checked_sub(module.imports.len())
            .and_then(|own| signature(*function_types.get(own)?).ok())
            .is_some_and(|signature| signature.is(params, result))
    };
    if realloc.is_some_and(|realloc| !is(realloc, &[Num::I32; 4], Some(Num::I32))) {
        return refused("a `cabi_realloc` of another type than the Component Model's");
    }
    let start = sections.iter().find(|(id, _)| *id == section::START);
    let start = start.map(|(_, body)| Reader(body).u32()).transpose()?;
    // The host calls it, so no engine sees that it is one, and checks this.
    if start.is_some_and(|start| !is(start, &[], None)) {
        return refused("a start function that takes or answers something");
    }
    check_elements(body(section::ELEMENT), &own)?;
    // The types the linker adds are after the script's.
    let flush = signatures.len() as u32;
    let [refuel, updating] = [flush + 1, flush + 2];
    let (exported, update, job) = exports(body(section::EXPORT), &module, start, &changing, is)?;
    let imported = match sharing {
        Sharing::Imported { is_shared } if has_jobs => Some(is_shared),
        _ => None,
    };
    let mut jobs = None;
    if has_jobs {
        let mut memory = body(section::MEMORY);
        if memory.u32()? != 1 {
            return refused("not one memory");
        }
        let [least, most] = limits(&mut memory, MAX_PAGES)?;
        jobs = Some([least, most].map(|pages| pages + module.hidden_pages()));
    }
    let (placed, place) = data(body(section::DATA), imported.is_some())?;
    let mut place = has_jobs.then_some(place);
    let has_count = sections.iter().any(|(id, _)| *id == section::DATA_COUNT);

    let mut out = Vec::with_capacity(wasm.len() * 3 / 2);
    out.extend(&wasm[..HEADER]);
    let mut has_globals = false;
    let mut pages = 0;
    let has_stack = module.stack.is_some();
    let globals_added = 1 + u32::from(CHECKS_ACCESS) + u32::from(has_stack);
    for (id, body) in &sections {
        let mut body = Reader(body);
        if *id > section::GLOBAL && !has_globals {
            has_globals = true;
            let mut globals = Vec::new();
            put(&mut globals, globals_added);
            globals.extend(added_globals(pages, has_stack));
            put_section(&mut out, section::GLOBAL, &globals);
        }
        let mut linked = Vec::with_capacity(body.0.len() + 16);
        if *id == section::CODE && imported.is_some() && !has_count {
            let mut count = Vec::new();
            put(&mut count, Reader(&placed).u32()?);
            put_section(&mut out, section::DATA_COUNT, &count);
        }
        match *id {
            section::TYPE => {
                put(&mut linked, body.u32()? + 3 + u32::from(has_jobs));
                linked.extend(body.0);
                linked.extend([FUNC_TYPE, 0, 1, I32]);
                linked.extend([FUNC_TYPE, 1, I32, 0]);
                linked.extend([FUNC_TYPE, 2, F32, I32, 0]);
                if has_jobs {
                    linked.extend([FUNC_TYPE, 0, 0]);
                }
            }
            section::IMPORT => {
                let count = module.imports.len() as u32;
                put(&mut linked, count + u32::from(imported.is_some()));
                for _ in &module.imports {
                    put_name(&mut linked, FLUSH.0);
                    put_name(&mut linked, FLUSH.1);
                    linked.push(check::FUNC);
                    put(&mut linked, flush);
                }
                if let (Some(is_shared), Some([least, most])) = (imported, jobs) {
                    put_name(&mut linked, MEMORY.0);
                    put_name(&mut linked, MEMORY.1);
                    linked.extend([check::MEMORY, 1 | u8::from(is_shared) << 1]);
                    put(&mut linked, least);
                    put(&mut linked, most);
                }
            }
            section::FUNCTION => {
                let added = 3 + u32::from(has_jobs) + u32::from(has_stack);
                put(&mut linked, body.u32()? + added);
                linked.extend(body.0);
                put(&mut linked, refuel);
                put(&mut linked, updating);
                // What refuses takes one number too.
                put(&mut linked, refuel);
                if has_jobs {
                    put(&mut linked, updating + 1);
                }
                if has_stack {
                    put(&mut linked, refuel);
                }
            }
            section::TABLE => {
                let count = body.u32()?;
                if count > 1 {
                    return refused("more than one table");
                }
                put(&mut linked, count);
                for _ in 0..count {
                    let ty = types(&mut body, 1)?;
                    let [least, most] = limits(&mut body, MAX_TABLE)?;
                    linked.extend(ty);
                    linked.push(1);
                    put(&mut linked, least);
                    put(&mut linked, most);
                }
            }
            section::MEMORY => {
                if body.u32()? != 1 {
                    return refused("not one memory");
                }
                let [least, most] = limits(&mut body, MAX_PAGES)?;
                pages = least + module.hidden_pages();
                if imported.is_some() {
                    continue;
                }
                linked.extend([1, 1]);
                put(&mut linked, pages);
                put(&mut linked, most + module.hidden_pages());
            }
            section::GLOBAL => {
                has_globals = true;
                put(&mut linked, body.u32()? + globals_added);
                linked.extend(body.0);
                linked.extend(added_globals(pages, has_stack));
            }
            section::EXPORT => linked.extend(&exported),
            section::START => continue,
            section::CODE => linked = code(body, &module, update, place.take(), job)?,
            section::DATA => linked.extend(&placed),
            _ => linked.extend(body.0),
        }
        put_section(&mut out, *id, &linked);
    }

    Ok(Script {
        code: out,
        jobs,
        has_device,
        has_inputs,
        has_workers,
        missing,
    })
}
