//! The threads that workers run on: one set for the process. A worker is on whichever is
//! free, one message at a time, so there may be more of them than threads. They are not
//! the threads of jobs, which a frame waits for: a message may take many frames.

use std::{
    collections::VecDeque,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{atomic::Ordering, Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};

use super::{Program, ThreadEnv, WorkerVm};
use crate::scene::Refused;
use crate::script::{
    contract::{Call, FAR},
    host::OUTSIDE,
    link::MAX_LANES,
    mailbox,
    runtime::THREADS,
    workers::{Held, APART, TOO_MANY, TOO_MANY_ANSWERS},
    ScriptError,
};

pub(crate) type Message = Vec<u8>;

pub(crate) fn len(message: &Message) -> usize {
    message.len()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a worker answered that its script has not collected.
#[derive(Default)]
pub(super) struct Answers(Mutex<Answered>);

#[derive(Default)]
struct Answered {
    all: Vec<Message>,
    held: Held,
    /// What stopped the worker.
    failure: Option<ScriptError>,
}

impl Answers {
    fn push(&self, answer: &[u8]) -> Result<(), Refused> {
        let mut answered = locked(&self.0);
        answered.held.add(answer.len(), TOO_MANY_ANSWERS)?;
        answered.all.push(answer.to_vec());

        Ok(())
    }

    /// Does what is on the tape of a worker, whose `memory` this is all of: the one call it
    /// may make, which is done at once.
    pub(super) fn hear(&self, memory: &mut [u8]) -> Result<(), Refused> {
        let word = |memory: &[u8], at: u32| {
            let bytes = memory.get(at as usize..)?.first_chunk()?;
            Some(u32::from_le_bytes(*bytes))
        };
        let end = word(memory, mailbox::TAPE_END).ok_or(OUTSIDE)?;
        let call = [0, 4, 8].map(|at| word(memory, mailbox::TAPE + at).unwrap_or_default());
        let [index, at, len] = call;
        if end != 12 || index != Call::WorkersAnswer as u32 | FAR {
            return Err(APART);
        }
        memory[mailbox::TAPE_END as usize..][..4].fill(0);
        let own = memory.get(mailbox::SIZE as usize..).ok_or(OUTSIDE)?;
        let answer = own
            .get(at as usize..)
            .and_then(|own| own.get(..len as usize));

        self.push(answer.ok_or(OUTSIDE)?)
    }
}

/// Refuses what a worker wrote on its tape and did not have done: it may only answer.
pub(super) fn is_apart(memory: &[u8]) -> Result<(), Refused> {
    match memory.get(mailbox::TAPE_END as usize..) {
        Some([0, 0, 0, 0, ..]) => Ok(()),
        _ => Err(APART),
    }
}

/// What a worker has yet to do.
#[derive(Default)]
struct Inbox {
    messages: VecDeque<Message>,
    /// Those, and the one that is being answered.
    held: Held,
    /// Whether a thread has it, or will.
    is_due: bool,
    /// Whether its script let go of it, or it was stopped.
    is_over: bool,
}

struct Shared {
    answers: Arc<Answers>,
    inbox: Mutex<Inbox>,
    program: Program,
    /// Made as its first message is answered, and used by one thread at a time.
    vm: Mutex<Option<WorkerVm>>,
}

impl Shared {
    /// Answers the next message. Whether there is another.
    fn go_on(&self) -> bool {
        let message = locked(&self.inbox).messages.pop_front();
        let mut vm = locked(&self.vm);
        if let Some(message) = &message {
            let answer = AssertUnwindSafe(|| {
                if vm.is_none() {
                    *vm = Some(WorkerVm::new(&self.program, Arc::clone(&self.answers))?);
                }
                vm.as_mut().map_or(Ok(()), |vm| vm.message(message))
            });
            let ran = catch_unwind(answer)
                .unwrap_or_else(|_| Err(ScriptError::Trap("the engine failed in a worker".into())));
            if let Err(why) = ran {
                locked(&self.answers.0).failure = Some(why);
                locked(&self.inbox).is_over = true;
            }
        }

        let mut inbox = locked(&self.inbox);
        inbox
            .held
            .remove(message.map_or(0, |message| message.len()));
        if inbox.is_over {
            inbox.messages.clear();
            *vm = None;
        }
        inbox.is_due = !inbox.messages.is_empty();

        inbox.is_due
    }
}

struct Due {
    /// Those with a message that no thread has.
    waiting: VecDeque<Arc<Shared>>,
    /// How many workers there are.
    workers: u32,
    /// How many threads there are, with those that are at a message of a worker that was
    /// dropped: a script that drops one after the other gets no more of them.
    threads: u32,
}

/// The threads. Each ends once there is no worker, and nobody waits for that: it may be long
/// at a message.
struct Crew {
    due: Mutex<Due>,
    wake: Condvar,
}

static CREW: Crew = Crew {
    due: Mutex::new(Due {
        waiting: VecDeque::new(),
        workers: 0,
        threads: 0,
    }),
    wake: Condvar::new(),
};

impl Crew {
    fn push(&self, worker: Arc<Shared>) {
        locked(&self.due).waiting.push_back(worker);
        self.wake.notify_one();
    }

    /// What a thread does until no script has workers.
    fn attend(&self) {
        let mut due = locked(&self.due);
        while due.workers > 0 {
            let Some(worker) = due.waiting.pop_front() else {
                due = self.wake.wait(due).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            drop(due);
            if worker.go_on() {
                // After the others that wait.
                self.push(worker);
            }
            due = locked(&self.due);
        }
        due.threads -= 1;
        // Of workers that were dropped.
        due.waiting.clear();
    }

    /// Counts one more worker, and has a thread for each, up to one less than there are
    /// cores. Whether there is any.
    fn join(&'static self) -> bool {
        let cores = thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
        let most = cores.min(THREADS.load(Ordering::Relaxed)).min(MAX_LANES);
        let mut due = locked(&self.due);
        due.workers += 1;
        let wanted = due.workers.min((most - 1).max(1));
        while due.threads < wanted {
            let thread = thread::Builder::new()
                .name("dotlottie-worker".into())
                .spawn(|| match ThreadEnv::new() {
                    Some(_env) => self.attend(),
                    None => locked(&self.due).threads -= 1,
                });
            if thread.is_err() {
                break;
            }
            due.threads += 1;
        }

        due.threads > 0
    }

    fn leave(&self) {
        let mut due = locked(&self.due);
        due.workers -= 1;
        if due.workers == 0 {
            drop(due);
            self.wake.notify_all();
        }
    }
}

#[cfg(test)]
pub(crate) fn threads() -> u32 {
    locked(&CREW.due).threads
}

/// A worker, as its script has it.
pub(crate) struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    pub(crate) fn start(program: &Program) -> Option<Self> {
        let worker = Self {
            shared: Arc::new(Shared {
                answers: Arc::default(),
                inbox: Mutex::default(),
                program: program.clone(),
                vm: Mutex::default(),
            }),
        };

        // Dropped, it is not counted any more.
        CREW.join().then_some(worker)
    }

    pub(crate) fn post(&mut self, message: &[u8]) -> Result<(), Refused> {
        let mut inbox = locked(&self.shared.inbox);
        if inbox.is_over {
            // Its script hears why as the next frame starts.
            return Ok(());
        }
        inbox.held.add(message.len(), TOO_MANY)?;
        inbox.messages.push_back(message.to_vec());
        if !std::mem::replace(&mut inbox.is_due, true) {
            drop(inbox);
            CREW.push(Arc::clone(&self.shared));
        }

        Ok(())
    }

    /// Puts what it answered after `answers`, or answers what stopped it.
    pub(crate) fn collect(&mut self, answers: &mut VecDeque<Message>) -> Result<(), ScriptError> {
        let mut answered = locked(&self.shared.answers.0);
        if let Some(why) = answered.failure.take() {
            return Err(why);
        }
        answers.extend(answered.all.drain(..));
        answered.held = Held::default();

        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut inbox = locked(&self.shared.inbox);
        inbox.is_over = true;
        inbox.messages.clear();
        drop(inbox);
        CREW.leave();
    }
}
