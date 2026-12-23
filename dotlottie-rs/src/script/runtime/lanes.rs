//! The threads a script's jobs run on. Each has an instance of its own of the
//! script's module, over the one memory there is, and takes the next job until
//! there is none. The thread that asked does too, so it never waits for one that
//! has not started, and goes on once every job is done: while any runs, nothing
//! else touches the memory.
//!
//! A job starts from the globals the script had as it asked, whichever thread it
//! is on and whatever ran there before: the same jobs do the same on any machine.

use std::{
    cell::UnsafeCell,
    hint,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{Globals, Lane, Seed};
use crate::script::{link::MAX_LANES, ScriptError};

/// How long a thread looks for more jobs before it sleeps, in which a script that asks
/// again finds it awake. Not a count: what one look takes differs by machine.
const LOOK: Duration = Duration::from_micros(20);

/// How many threads run jobs, for a bench to compare.
#[cfg(feature = "script-bench")]
pub(crate) static LANES: AtomicU32 = AtomicU32::new(MAX_LANES);

/// What one call has run.
pub(super) struct Round {
    pub(super) count: u32,
    /// What the jobs may use between them.
    pub(super) fuel: i32,
    pub(super) globals: Globals,
    /// Where the stacks of the threads are, for `stack_top`.
    pub(super) stacks: u32,
}

/// What the threads share. None of it is allocated anew for a round.
struct Shared {
    /// Which round it is, and below that how many of its jobs are not started: in one
    /// number, so that a job is only ever taken from the round that is on.
    ticket: AtomicU64,
    done: AtomicU32,
    has_failed: AtomicBool,
    spent: AtomicI64,
    /// Written before a ticket names its jobs, and not again until all are done.
    round: UnsafeCell<Round>,
    /// What stopped the first job that failed.
    failure: Mutex<Option<ScriptError>>,
    is_over: Mutex<bool>,
    wake: Condvar,
}

// SAFETY: `round` is read by who took a job of it, and written when there is none that
// is not done. The ticket and `done` have either see what the other did.
unsafe impl Sync for Shared {}
// SAFETY: as above. What engines name in it is of all threads.
unsafe impl Send for Shared {}

/// Looks whether `is_so` for as long as [`LOOK`], and answers whether it came to be.
fn look(is_so: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        for _ in 0..32 {
            if is_so() {
                return true;
            }
            hint::spin_loop();
        }
        if start.elapsed() >= LOOK {
            return false;
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A job that was taken. It is done when this goes, even if the engine panics: who
/// asked for it waits for that.
struct Taken<'a>(&'a Shared);

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            let why = ScriptError::Trap("the engine failed in a job".into());
            locked(&self.0.failure).get_or_insert(why);
        }
        self.0.done.fetch_add(1, Ordering::Release);
    }
}

impl Shared {
    /// Runs jobs until none is left to start, and answers the ticket then.
    fn work(&self, lane: &mut Lane) -> u64 {
        loop {
            let ticket = self.ticket.load(Ordering::Acquire);
            let left = ticket as u32;
            if left == 0 {
                return ticket;
            }
            let taken = self.ticket.compare_exchange_weak(
                ticket,
                ticket - 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
            if taken.is_err() {
                continue;
            }
            let _taken = Taken(self);
            if !self.has_failed.load(Ordering::Relaxed) {
                // SAFETY: a job of it was taken, and is not done.
                let round = unsafe { &*self.round.get() };
                self.job(lane, round, round.count - left);
            }
        }
    }

    fn job(&self, lane: &mut Lane, round: &Round, index: u32) {
        // What the jobs done have left it: if all of them fit, each does.
        let left = i64::from(round.fuel) - self.spent.load(Ordering::Relaxed);
        let ran = match i32::try_from(left) {
            Ok(fuel @ 0..) => lane.job(round, index, fuel).map(|after| fuel - after),
            _ => Err(ScriptError::OutOfFuel),
        };
        match ran {
            Ok(spent) => {
                self.spent.fetch_add(spent.into(), Ordering::Relaxed);
            }
            Err(why) => {
                self.has_failed.store(true, Ordering::Relaxed);
                locked(&self.failure).get_or_insert(why);
            }
        }
    }

    /// What a thread does until the script is unloaded.
    fn attend(&self, lane: &mut Lane) {
        loop {
            let seen = self.work(lane);
            if look(|| self.ticket.load(Ordering::Relaxed) != seen) {
                continue;
            }
            let mut is_over = locked(&self.is_over);
            while !*is_over && self.ticket.load(Ordering::Relaxed) == seen {
                is_over = self
                    .wake
                    .wait(is_over)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if *is_over {
                return;
            }
        }
    }
}

pub(super) struct Lanes {
    has_started: bool,
    own: Lane,
    round: u32,
    seed: Seed,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Lanes {
    pub(super) fn new(seed: Seed) -> Result<Self, ScriptError> {
        let round = Round {
            count: 0,
            fuel: 0,
            globals: Globals::default(),
            stacks: 0,
        };

        Ok(Self {
            has_started: false,
            own: Lane::new(&seed, 0)?,
            round: 0,
            seed,
            shared: Arc::new(Shared {
                ticket: AtomicU64::new(0),
                done: AtomicU32::new(0),
                has_failed: AtomicBool::new(false),
                spent: AtomicI64::new(0),
                round: UnsafeCell::new(round),
                failure: Mutex::new(None),
                is_over: Mutex::new(false),
                wake: Condvar::new(),
            }),
            threads: Vec::new(),
        })
    }

    /// Whether it was said where the stacks are.
    pub(super) fn has_stacks(&self) -> bool {
        // SAFETY: it is written only by `place`, which has this to itself.
        unsafe { (*self.shared.round.get()).stacks != 0 }
    }

    /// Has the stacks of all threads at `stacks`.
    pub(super) fn place(&mut self, stacks: u32) {
        // SAFETY: there was no round, and no thread to read it.
        unsafe { (*self.shared.round.get()).stacks = stacks };
    }

    /// Starts the other threads. Where one cannot be, there are fewer.
    fn start(&mut self) {
        self.has_started = true;
        let cores = thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
        #[cfg(feature = "script-bench")]
        let cores = cores.min(LANES.load(Ordering::Relaxed));
        for index in 1..cores.min(MAX_LANES) {
            let (shared, seed) = (Arc::clone(&self.shared), self.seed.clone());
            let thread = thread::Builder::new()
                .name("dotlottie-job".into())
                .spawn(move || {
                    if let Ok(mut lane) = Lane::new(&seed, index) {
                        shared.attend(&mut lane);
                    }
                });
            self.threads.extend(thread);
        }
    }

    /// Runs `count` jobs, with at most `fuel`, and answers how much of it is left. `keep`
    /// writes what the globals are.
    ///
    /// # Safety
    /// Nothing but the jobs touches the script's memory meanwhile, or has it grow.
    pub(super) unsafe fn run(
        &mut self,
        count: u32,
        fuel: i32,
        keep: impl FnOnce(&mut Globals),
    ) -> Result<i32, ScriptError> {
        if count == 0 {
            return Ok(fuel);
        }
        if count > 1 && !self.has_started {
            self.start();
        }
        let shared = &*self.shared;
        // SAFETY: every job of the round before is done.
        let round = unsafe { &mut *shared.round.get() };
        (round.count, round.fuel) = (count, fuel);
        keep(&mut round.globals);
        shared.done.store(0, Ordering::Relaxed);
        shared.has_failed.store(false, Ordering::Relaxed);
        shared.spent.store(0, Ordering::Relaxed);

        self.round = self.round.wrapping_add(1);
        let ticket = u64::from(self.round) << 32 | u64::from(count);
        shared.ticket.store(ticket, Ordering::Release);
        if !self.threads.is_empty() {
            // One that saw no job is asleep by the time this is let go.
            drop(locked(&shared.is_over));
            shared.wake.notify_all();
        }
        shared.work(&mut self.own);
        let is_done = || shared.done.load(Ordering::Acquire) == count;
        if !look(is_done) {
            while !is_done() {
                thread::yield_now();
            }
        }

        if let Some(why) = locked(&shared.failure).take() {
            return Err(why);
        }
        let left = i64::from(fuel) - shared.spent.load(Ordering::Relaxed);

        i32::try_from(left)
            .ok()
            .filter(|left| *left >= 0)
            .ok_or(ScriptError::OutOfFuel)
    }
}

impl Drop for Lanes {
    fn drop(&mut self) {
        *locked(&self.shared.is_over) = true;
        self.shared.wake.notify_all();
        for thread in self.threads.drain(..) {
            // One that panicked has nothing more to say.
            let _ = thread.join();
        }
    }
}
