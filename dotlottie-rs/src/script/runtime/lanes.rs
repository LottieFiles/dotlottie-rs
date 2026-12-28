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

const LOOK: Duration = Duration::from_micros(20);

pub(super) struct Round {
    pub(super) count: u32,
    pub(super) fuel: i32,
    pub(super) globals: Globals,
    pub(super) stacks: u32,
}

struct Shared {
    ticket: AtomicU64,
    done: AtomicU32,
    has_failed: AtomicBool,
    spent: AtomicI64,
    round: UnsafeCell<Round>,
    failure: Mutex<Option<ScriptError>>,
    inside: AtomicU32,
    lanes: [Mutex<Option<Lane>>; MAX_LANES as usize],
    without: AtomicU32,
}

unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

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
                let round = unsafe { &*self.round.get() };
                self.job(lane, round, round.count - left);
            }
        }
    }

    fn job(&self, lane: &mut Lane, round: &Round, index: u32) {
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

    fn has_job(&self, index: u32) -> bool {
        self.ticket.load(Ordering::Relaxed) as u32 != 0
            && self.without.load(Ordering::Relaxed) & 1 << index == 0
    }
}

struct Inside(Arc<Shared>);

impl Inside {
    fn new(shared: &Arc<Shared>) -> Self {
        shared.inside.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(shared))
    }

    fn attend(&self, pool: &Common, index: u32, seed: &Seed) {
        let shared = &*self.0;
        let mut lane = locked(&shared.lanes[index as usize]);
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

struct Common {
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
        drop(locked(&self.scripts));
        self.wake.notify_all();
    }

    fn attend(&self, index: u32) {
        loop {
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
            let _ = thread.join();
        }
    }
}

pub(super) struct Lanes {
    own: Lane,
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

    pub(super) fn place(&mut self, stacks: u32) {
        unsafe { (*self.shared.round.get()).stacks = stacks };
    }

    fn enlist(&mut self) {
        let pool = Pool::get();
        let script = (Arc::clone(&self.shared), self.seed.clone());
        locked(&pool.common.scripts).all.push(script);
        self.pool = Some(pool);
    }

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
        pool.common.epoch.fetch_add(1, Ordering::Release);
        while self.shared.inside.load(Ordering::Acquire) != 0 {
            thread::yield_now();
        }
        for lane in &self.shared.lanes {
            locked(lane).take();
        }
    }
}
