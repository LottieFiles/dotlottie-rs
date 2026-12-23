//! The threads that jobs run on: one set for the process, that all scripts share. On each
//! a script has an instance of its own of its module, over the one memory it has, which is
//! made the first time that thread runs a job of it. A thread takes the next job until
//! there is none. The one that asked does too, so it never waits for one that has not
//! started, and goes on once every job is done: while any runs, nothing else touches the
//! memory.
//!
//! A job starts from the globals the script had as it asked, whichever thread it
//! is on and whatever ran there before: the same jobs do the same on any machine.

use std::{
    cell::UnsafeCell,
    hint,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{Globals, Lane, Seed, ThreadEnv};
use crate::script::{link::MAX_LANES, runtime::THREADS, ScriptError};

/// How long a thread looks for more jobs before it sleeps, in which a script that asks
/// again finds it awake. Not a count: what one look takes differs by machine.
const LOOK: Duration = Duration::from_micros(20);

/// What one call has run.
pub(super) struct Round {
    pub(super) count: u32,
    /// What the jobs may use between them.
    pub(super) fuel: i32,
    pub(super) globals: Globals,
    /// Where the stacks of the threads are, for `stack_top`.
    pub(super) stacks: u32,
}

/// What the threads share of a script. None of it is allocated anew for a round.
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
    /// How many threads of the pool may use what the script has.
    inside: AtomicU32,
    /// Of each thread by its number, what it runs jobs with. Only it uses that, until the
    /// script goes.
    lanes: [Mutex<Option<Lane>>; MAX_LANES as usize],
    /// A bit for each thread that could not have one.
    without: AtomicU32,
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

    /// Whether it has a job that the thread `index` could take.
    fn has_job(&self, index: u32) -> bool {
        self.ticket.load(Ordering::Relaxed) as u32 != 0
            && self.without.load(Ordering::Relaxed) & 1 << index == 0
    }
}

/// A thread of the pool that may use what a script has, which waits for it to go.
struct Inside(Arc<Shared>);

impl Inside {
    /// Only for a script that the pool has, with the pool locked.
    fn new(shared: &Arc<Shared>) -> Self {
        shared.inside.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(shared))
    }

    /// Runs jobs of the script for as long as it has any every now and then.
    fn attend(&self, pool: &Common, index: u32, seed: &Seed) {
        let shared = &*self.0;
        let mut lane = locked(&shared.lanes[index as usize]);
        // It has one before it takes a job, which is lost if there is nothing to run it.
        if lane.is_none() {
            *lane = Lane::new(seed, index).ok();
        }
        let Some(lane) = lane.as_mut() else {
            shared.without.fetch_or(1 << index, Ordering::Relaxed);
            return;
        };
        loop {
            let seen = pool.epoch.load(Ordering::Acquire);
            shared.work(lane);
            let is_other = look(|| pool.epoch.load(Ordering::Relaxed) != seen);
            if !is_other || !shared.has_job(index) {
                return;
            }
        }
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        self.0.inside.fetch_sub(1, Ordering::Release);
    }
}

/// What the threads of the pool share.
struct Common {
    /// Goes on whenever there may be something else to do.
    epoch: AtomicU32,
    scripts: Mutex<Scripts>,
    wake: Condvar,
}

#[derive(Default)]
struct Scripts {
    all: Vec<(Arc<Shared>, Seed)>,
    is_over: bool,
}

impl Common {
    fn tell(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
        // One that saw nothing to do is asleep by the time this is let go.
        drop(locked(&self.scripts));
        self.wake.notify_all();
    }

    /// What a thread does until there is no script that has jobs.
    fn attend(&self, index: u32) {
        loop {
            // Before it looks for one, or it could sleep through what came since.
            let seen = self.epoch.load(Ordering::Acquire);
            let mut scripts = locked(&self.scripts);
            if scripts.is_over {
                return;
            }
            let found = scripts.all.iter().find(|(shared, _)| shared.has_job(index));
            let found = found.filter(|_| index < THREADS.load(Ordering::Relaxed));
            if let Some((shared, seed)) = found {
                let (inside, seed) = (Inside::new(shared), seed.clone());
                drop(scripts);
                let ran = catch_unwind(AssertUnwindSafe(|| inside.attend(self, index, &seed)));
                if ran.is_err() {
                    // The engine failed there. The other scripts still have this thread.
                    inside.0.without.fetch_or(1 << index, Ordering::Relaxed);
                }
                continue;
            }
            while !scripts.is_over && self.epoch.load(Ordering::Relaxed) == seen {
                scripts = self
                    .wake
                    .wait(scripts)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

/// The threads, for as long as a script has it.
struct Pool {
    common: Arc<Common>,
    cores: u32,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Pool {
    fn get() -> Arc<Self> {
        static POOL: Mutex<Weak<Pool>> = Mutex::new(Weak::new());

        let mut pool = locked(&POOL);
        if let Some(pool) = pool.upgrade() {
            return pool;
        }
        let made = Arc::new(Self {
            common: Arc::new(Common {
                epoch: AtomicU32::new(0),
                scripts: Mutex::default(),
                wake: Condvar::new(),
            }),
            cores: thread::available_parallelism().map_or(1, |cores| cores.get() as u32),
            threads: Mutex::default(),
        });
        *pool = Arc::downgrade(&made);

        made
    }

    /// Has as many threads as there may be. Where one cannot be, there are fewer.
    fn start(&self) {
        let mut threads = locked(&self.threads);
        let most = self
            .cores
            .min(THREADS.load(Ordering::Relaxed))
            .min(MAX_LANES);
        for index in threads.len() as u32 + 1..most {
            let common = Arc::clone(&self.common);
            let thread = thread::Builder::new()
                .name("dotlottie-job".into())
                .spawn(move || {
                    if let Some(_env) = ThreadEnv::new() {
                        common.attend(index);
                    }
                });
            let Ok(thread) = thread else {
                return;
            };
            threads.push(thread);
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        locked(&self.common.scripts).is_over = true;
        self.common.tell();
        for thread in locked(&self.threads).drain(..) {
            // One that panicked has nothing more to say.
            let _ = thread.join();
        }
    }
}

pub(super) struct Lanes {
    own: Lane,
    /// Once there was work for more than one thread.
    pool: Option<Arc<Pool>>,
    round: u32,
    seed: Seed,
    shared: Arc<Shared>,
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
            own: Lane::new(&seed, 0)?,
            pool: None,
            round: 0,
            seed,
            shared: Arc::new(Shared {
                ticket: AtomicU64::new(0),
                done: AtomicU32::new(0),
                has_failed: AtomicBool::new(false),
                spent: AtomicI64::new(0),
                round: UnsafeCell::new(round),
                failure: Mutex::new(None),
                inside: AtomicU32::new(0),
                lanes: Default::default(),
                without: AtomicU32::new(0),
            }),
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

    /// Has the threads of the pool take jobs of this script.
    fn enlist(&mut self) {
        let pool = Pool::get();
        let script = (Arc::clone(&self.shared), self.seed.clone());
        locked(&pool.common.scripts).all.push(script);
        self.pool = Some(pool);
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
        let is_split = count > 1 && THREADS.load(Ordering::Relaxed) > 1;
        if is_split && self.pool.is_none() {
            self.enlist();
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
        if let Some(pool) = self.pool.as_ref().filter(|_| is_split) {
            pool.start();
            pool.common.tell();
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
        let Some(pool) = &self.pool else {
            return;
        };
        let is_other = |(shared, _): &(Arc<Shared>, Seed)| !Arc::ptr_eq(shared, &self.shared);
        locked(&pool.common.scripts).all.retain(is_other);
        // One that looks for more of its jobs goes to look elsewhere.
        pool.common.epoch.fetch_add(1, Ordering::Release);
        while self.shared.inside.load(Ordering::Acquire) != 0 {
            thread::yield_now();
        }
        // The instances go before what they are made of, whatever thread has a hold of this.
        for lane in &self.shared.lanes {
            locked(lane).take();
        }
    }
}
