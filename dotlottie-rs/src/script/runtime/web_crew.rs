//! What runs the workers of scripts in a browser: workers of its own, of which each has
//! some of them, as in `threads.js`. Nothing is shared with those, so it works on any page.
//!
//! Where there are none, as a page may forbid them, the thread of the player does what they
//! would: a message of each as a frame starts.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::{Rc, Weak},
    sync::atomic::Ordering,
};

use js_sys::{
    Array, ArrayBuffer, Function, Object, Reflect, Uint8Array,
    WebAssembly::{Global, Instance, Memory, Module},
};
use wasm_bindgen::prelude::*;

use super::{
    close, cores, export, lanes, memory, object, said, threads_url, uncompiled, Bytes, Thread,
};
use crate::scene::Refused;
use crate::script::{
    contract::{Call, FAR},
    host::OUTSIDE,
    link::{
        Script, FLUSH, FUEL, INITIALIZE, MAX_LANES, MEMORY, MESSAGE, PLACE, REFUEL, ROOM, START,
    },
    mailbox::{SIZE, TAPE, TAPE_END},
    runtime::THREADS,
    workers::{Held, APART, MAX_HELD, MAX_WAITING, TOO_MANY, TOO_MANY_ANSWERS},
    ScriptError, MESSAGE_FUEL, START_FUEL,
};

pub(crate) type Message = ArrayBuffer;

pub(crate) fn len(message: &Message) -> usize {
    message.byte_length() as usize
}

/// What the workers of a script are made of.
#[derive(Clone)]
pub(crate) struct Program {
    module: Module,
    /// Of what memory its instances are, if that is not their own.
    pages: Option<[u32; 2]>,
}

impl Program {
    pub(super) fn new(module: &Module, linked: &Script) -> Self {
        Self {
            module: module.clone(),
            pages: linked.jobs,
        }
    }

    /// What `threads.js` makes one of.
    fn message(&self) -> Result<JsValue, JsValue> {
        let layout = object(&[
            ("own", &SIZE.into()),
            ("end", &TAPE_END.into()),
            ("tape", &TAPE.into()),
            ("answer", &(Call::WorkersAnswer as u32 | FAR).into()),
            ("limit", &(MAX_WAITING as u32).into()),
            ("most", &(MAX_HELD as u32).into()),
        ])?;
        let pages = self
            .pages
            .map(|pages| Array::from_iter(pages.map(JsValue::from)));

        object(&[
            ("module", self.module.as_ref()),
            ("pages", &pages.into()),
            ("isShared", &lanes::can_share().into()),
            ("layout", &layout),
        ])
    }
}

/// Where a worker is.
enum Place {
    /// It is to be in a thread that has not said that it is there.
    Coming,
    There,
    /// On the thread of the player, once it was needed.
    Here(Option<Box<Own>>),
}

/// A worker, as the player has it.
struct Shared {
    place: Place,
    program: Program,
    /// What is to be sent, or to be done here.
    messages: VecDeque<Message>,
    answers: Vec<Message>,
    /// Those that were not collected: a page that draws nothing goes on to hear of more.
    answered: Held,
    /// What was not answered yet.
    held: Held,
    failure: Option<ScriptError>,
}

type Told = Closure<dyn FnMut(JsValue)>;

/// A thread, and which workers it has.
struct Hand {
    /// `None` once it turned out that there is none.
    thread: RefCell<Option<Thread>>,
    is_ready: Cell<bool>,
    workers: RefCell<Vec<(u32, Rc<RefCell<Shared>>)>>,
    /// What the thread calls as it has a message, and as it fails.
    told: RefCell<Vec<Told>>,
}

impl Hand {
    fn new() -> Rc<Self> {
        let hand = Rc::new(Self {
            thread: RefCell::new(None),
            is_ready: Cell::new(false),
            workers: RefCell::default(),
            told: RefCell::default(),
        });
        if let Ok(thread) = threads_url().and_then(|url| Thread::new(&url)) {
            let on = |tell: fn(&Self, &JsValue)| {
                let hand = Rc::downgrade(&hand);
                Closure::<dyn FnMut(JsValue)>::new(move |event| {
                    if let Some(hand) = hand.upgrade() {
                        tell(&hand, &event);
                    }
                })
            };
            let (heard, failed) = (on(Self::hear), on(|hand, _| hand.fail()));
            thread.set_onmessage(Some(heard.as_ref().unchecked_ref()));
            thread.set_onerror(Some(failed.as_ref().unchecked_ref()));
            // It answers any that it is there.
            let is_sent = thread.post(&Object::new()).is_ok();
            *hand.told.borrow_mut() = vec![heard, failed];
            *hand.thread.borrow_mut() = is_sent.then_some(thread);
        }

        hand
    }

    fn worker(&self, id: u32) -> Option<Rc<RefCell<Shared>>> {
        let workers = self.workers.borrow();
        let found = workers.iter().find(|(own, _)| *own == id);

        found.map(|(_, worker)| Rc::clone(worker))
    }

    fn hear(&self, event: &JsValue) {
        let get = |of: &JsValue, name: &str| Reflect::get(of, &name.into()).unwrap_or_default();
        let data = get(event, "data");
        if get(&data, "isReady").is_truthy() {
            self.is_ready.set(true);
            for (id, worker) in &*self.workers.borrow() {
                self.settle(*id, worker);
            }
            return;
        }
        // One that was dropped has nothing more to say.
        let id = get(&data, "id").as_f64().unwrap_or_default() as u32;
        let Some(worker) = self.worker(id) else {
            return;
        };
        let mut worker = worker.borrow_mut();
        if worker.failure.is_some() {
            return;
        }
        if let Ok(answer) = get(&data, "answer").dyn_into() {
            match worker.answered.add(len(&answer), TOO_MANY_ANSWERS) {
                Ok(()) => worker.answers.push(answer),
                Err(why) => {
                    worker.failure = Some(ScriptError::Refused(why));
                    worker.answers.clear();
                    self.forget(id);
                }
            }
        } else if let Some(len) = get(&data, "done").as_f64() {
            worker.held.remove(len as usize);
        } else {
            let why = get(&data, "failed");
            let refused = match get(&why, "refused").as_f64() {
                Some(1.0) => Some(APART),
                Some(2.0) => Some(OUTSIDE),
                Some(3.0) => Some(TOO_MANY_ANSWERS),
                _ => None,
            };
            let words = || get(&why, "words").as_string().unwrap_or_default();
            worker.failure = Some(match refused {
                Some(why) => ScriptError::Refused(why),
                None if get(&why, "isSpent").is_truthy() => ScriptError::OutOfFuel,
                None => ScriptError::Trap(format!("in a worker, {}", words())),
            });
        }
    }

    /// Has the thread let go of a worker, once it has done what that was sent.
    fn forget(&self, id: u32) {
        if let Some(thread) = &*self.thread.borrow() {
            // If it cannot be told it keeps a memory until it ends.
            let _ = object(&[("id", &id.into())]).and_then(|gone| thread.post(&gone));
        }
    }

    /// The thread cannot be, or is no more.
    fn fail(&self) {
        let was_ready = self.is_ready.replace(false);
        if let Some(thread) = self.thread.borrow_mut().take() {
            end(&thread, was_ready);
        }
        for (id, worker) in &*self.workers.borrow() {
            if was_ready {
                let why = "a browser ended the thread of a worker".into();
                worker.borrow_mut().failure = Some(ScriptError::Trap(why));
            } else {
                self.settle(*id, worker);
            }
        }
    }

    /// Has a worker where it is to be, as far as that is known.
    fn settle(&self, id: u32, worker: &RefCell<Shared>) {
        let mut worker = worker.borrow_mut();
        let thread = self.thread.borrow();
        let Some(thread) = &*thread else {
            worker.place = Place::Here(None);
            return;
        };
        if !self.is_ready.get() {
            return;
        }
        let made = worker.program.message();
        let made = made.and_then(|make| object(&[("id", &id.into()), ("make", &make)]));
        if made.and_then(|make| thread.post(&make)).is_err() {
            worker.place = Place::Here(None);
            return;
        }
        worker.place = Place::There;
        while let Some(message) = worker.messages.pop_front() {
            send(thread, id, &message);
        }
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.get_mut() {
            end(thread, self.is_ready.get());
        }
    }
}

/// Has a thread do no more. What a browser still has to tell of it finds nobody.
fn end(thread: &Thread, is_ready: bool) {
    thread.set_onmessage(None);
    thread.set_onerror(None);
    if is_ready {
        thread.terminate();
    } else {
        close(thread);
    }
}

/// Sends a message to a worker, which then has it, and this has not.
fn send(thread: &Thread, id: u32, message: &Message) {
    // It fails only for what cannot be sent, and a buffer can.
    let _ = object(&[("id", &id.into()), ("message", message)])
        .and_then(|sent| thread.post_with(&sent, &Array::of1(message)));
}

/// The threads, for as long as there is a worker.
#[derive(Default)]
struct Crew {
    hands: RefCell<Vec<Rc<Hand>>>,
    /// How many workers there were.
    made: Cell<u32>,
}

impl Crew {
    fn get() -> Rc<Self> {
        thread_local! {
            static CREW: RefCell<Weak<Crew>> = const { RefCell::new(Weak::new()) };
        }

        CREW.with_borrow_mut(|crew| {
            crew.upgrade().unwrap_or_else(|| {
                let made = Rc::default();
                *crew = Rc::downgrade(&made);
                made
            })
        })
    }

    /// The thread for one more worker: one that has none, or a new one, up to one less than
    /// there are cores, or that which has the fewest.
    fn hand(&self) -> Rc<Hand> {
        let count = |hand: &Rc<Hand>| hand.workers.borrow().len();
        let mut hands = self.hands.borrow_mut();
        let most = cores().min(THREADS.load(Ordering::Relaxed)).min(MAX_LANES);
        let free = hands.iter().min_by_key(|hand| count(hand));
        match free {
            Some(hand) if count(hand) == 0 || hands.len() + 1 >= most.max(2) as usize => {
                Rc::clone(hand)
            }
            _ => {
                let hand = Hand::new();
                hands.push(Rc::clone(&hand));
                hand
            }
        }
    }
}

/// A worker, as its script has it.
pub(crate) struct Worker {
    hand: Rc<Hand>,
    id: u32,
    shared: Rc<RefCell<Shared>>,
    /// After the hand, as that has a thread.
    _crew: Rc<Crew>,
}

impl Worker {
    #[allow(clippy::unnecessary_wraps, reason = "elsewhere there may be none")]
    pub(crate) fn start(program: &Program) -> Option<Self> {
        let crew = Crew::get();
        let id = crew.made.get().wrapping_add(1);
        crew.made.set(id);
        let hand = crew.hand();
        let shared = Rc::new(RefCell::new(Shared {
            place: Place::Coming,
            program: program.clone(),
            messages: VecDeque::new(),
            answers: Vec::new(),
            answered: Held::default(),
            held: Held::default(),
            failure: None,
        }));
        hand.settle(id, &shared);
        hand.workers.borrow_mut().push((id, Rc::clone(&shared)));

        Some(Self {
            hand,
            id,
            shared,
            _crew: crew,
        })
    }

    pub(crate) fn post(&mut self, message: &[u8]) -> Result<(), Refused> {
        let mut shared = self.shared.borrow_mut();
        shared.held.add(message.len(), TOO_MANY)?;
        let message = Uint8Array::from(message).buffer();
        match (&shared.place, &*self.hand.thread.borrow()) {
            (Place::There, Some(thread)) => send(thread, self.id, &message),
            _ => shared.messages.push_back(message),
        }

        Ok(())
    }

    /// Puts what it answered after `answers`, or answers what stopped it.
    pub(crate) fn collect(&mut self, answers: &mut VecDeque<Message>) -> Result<(), ScriptError> {
        let mut shared = self.shared.borrow_mut();
        if let Some(why) = shared.failure.take() {
            return Err(why);
        }
        answers.extend(shared.answers.drain(..));
        shared.answered = Held::default();
        let Shared {
            place: Place::Here(own),
            messages,
            program,
            held,
            ..
        } = &mut *shared
        else {
            return Ok(());
        };
        let Some(message) = messages.pop_front() else {
            return Ok(());
        };
        if own.is_none() {
            *own = Some(Box::new(Own::new(program)?));
        }
        held.remove(len(&message));

        own.as_mut()
            .map_or(Ok(()), |own| own.message(&message, answers))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.hand
            .workers
            .borrow_mut()
            .retain(|(id, _)| *id != self.id);
        self.hand.forget(self.id);
    }
}

/// What a worker on the player's own thread has done of its calls.
#[derive(Default)]
struct Heard {
    bytes: Option<Bytes>,
    answers: Vec<Message>,
    held: Held,
    refused: Option<Refused>,
}

impl Heard {
    /// Does the one call that it may make: as `flush` in `threads.js`.
    fn hear(&mut self) -> Result<(), Refused> {
        let bytes = self.bytes.as_mut().ok_or(OUTSIDE)?;
        bytes.refresh();
        let [index, at, len] = [0, 1, 2].map(|nth| bytes.words.get_index(TAPE / 4 + nth));
        if bytes.words.get_index(TAPE_END / 4) != 12 || index != Call::WorkersAnswer as u32 | FAR {
            return Err(APART);
        }
        bytes.words.set_index(TAPE_END / 4, 0);
        let answer = bytes.range(at, len)?;
        self.held.add(len as usize, TOO_MANY_ANSWERS)?;
        // One of its own, which is not shared.
        let own = Uint8Array::new_with_length(len);
        own.set(&answer, 0);
        self.answers.push(own.buffer());

        Ok(())
    }
}

/// A worker on the player's own thread.
struct Own {
    exports: Object,
    fuel: Global,
    heard: Rc<RefCell<Heard>>,
    _flush: Closure<dyn Fn() -> i32>,
}

impl Own {
    fn new(program: &Program) -> Result<Self, ScriptError> {
        let heard = Rc::new(RefCell::new(Heard::default()));
        let hearing = Rc::clone(&heard);
        let flush: Box<dyn Fn() -> i32> = Box::new(move || {
            let why = {
                let heard = &mut *hearing.borrow_mut();
                heard.refused = heard.hear().err();
                heard.refused
            };
            // Nothing is borrowed any more: what throws leaves all as it is.
            why.map_or(0, |why| wasm_bindgen::throw_str(why))
        });
        let flush = Closure::wrap(flush);
        let given = program
            .pages
            .map(|[least, most]| memory(least, most, false));
        let given = given.transpose().map_err(uncompiled)?;
        let functions = object(&[
            (FLUSH.1, flush.as_ref()),
            (
                MEMORY.1,
                given.as_ref().map_or(&JsValue::UNDEFINED, AsRef::as_ref),
            ),
        ]);
        let imports = functions.and_then(|functions| object(&[(FLUSH.0, &functions)]));
        let imports = imports.map_err(uncompiled)?;
        let instance = Instance::new(&program.module, imports.unchecked_ref());
        let exports = instance.map_err(uncompiled)?.exports();
        let is_given = given.is_some();
        let own: Memory = given.map_or_else(|| export(&exports, "memory"), Ok)?;
        heard.borrow_mut().bytes = Some(Bytes::new(own, false));
        let own = Self {
            fuel: export(&exports, FUEL)?,
            exports,
            heard,
            _flush: flush,
        };
        for name in [is_given.then_some(PLACE), Some(START), Some(INITIALIZE)] {
            if let Some(name) = name.filter(|name| export::<Function>(&own.exports, name).is_ok()) {
                own.run(name, START_FUEL, &[])?;
            }
        }

        Ok(own)
    }

    fn message(
        &mut self,
        message: &Message,
        answers: &mut VecDeque<Message>,
    ) -> Result<(), ScriptError> {
        let len = message.byte_length();
        let room = [0, 0, 1, len as i32];
        let at = self.run(ROOM, MESSAGE_FUEL, &room)?;
        {
            let heard = &mut *self.heard.borrow_mut();
            let bytes = heard.bytes.as_mut();
            let bytes = bytes.ok_or(ScriptError::Refused(OUTSIDE))?;
            bytes.refresh();
            let room = bytes.range(at as u32, len).map_err(ScriptError::Refused)?;
            room.set(&Uint8Array::new(message), 0);
        }
        self.run(MESSAGE, MESSAGE_FUEL, &[at, len as i32])?;
        let heard = &mut *self.heard.borrow_mut();
        heard.held = Held::default();
        answers.extend(heard.answers.drain(..));

        Ok(())
    }

    /// Runs what is exported as `name`, with at most `fuel`, and answers what it did.
    fn run(&self, name: &'static str, fuel: i32, args: &[i32]) -> Result<i32, ScriptError> {
        let refuel: Function = export(&self.exports, REFUEL)?;
        let function: Function = export(&self.exports, name)?;
        let args = args.iter().copied().map(JsValue::from).collect();
        let ran = refuel
            .call1(&JsValue::UNDEFINED, &fuel.into())
            .and_then(|_| function.apply(&JsValue::UNDEFINED, &args));
        let heard = &mut *self.heard.borrow_mut();
        if let Some(why) = heard.refused.take() {
            return Err(ScriptError::Refused(why));
        }
        let answer = ran.map_err(|thrown| match self.fuel.value().as_f64() {
            Some(..0.0) => ScriptError::OutOfFuel,
            _ => ScriptError::Trap(format!("in a worker, {}", said(&thrown))),
        })?;
        if let Some(bytes) = &mut heard.bytes {
            bytes.refresh();
            if bytes.words.get_index(TAPE_END / 4) != 0 {
                return Err(ScriptError::Refused(APART));
            }
        }

        Ok(answer.as_f64().unwrap_or_default() as i32)
    }
}
