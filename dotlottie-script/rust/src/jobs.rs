//! Work on every core, within a frame: [`run`]. What takes longer than one is for a
//! [`Worker`](crate::Worker).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::raw::dotlottie::script::jobs as raw;

/// How many parts the items are split in: enough for a core that is done early to find
/// more, and for a slow one to hold the others back only for a little.
const PARTS: usize = 32;

/// What the jobs that run do, or null.
static TASK: AtomicPtr<Task<'static>> = AtomicPtr::new(std::ptr::null_mut());

struct Task<'a>(&'a (dyn Fn(usize) + Sync));

/// The items, of which each part takes its own.
struct Items<T>(*mut T);

// SAFETY: no two parts take the same item, and an item may be sent.
unsafe impl<T: Send> Sync for Items<T> {}

impl<T> Items<T> {
    /// # Safety
    /// `start..end` is within the items, and no one else has them.
    unsafe fn part(&self, start: usize, end: usize) -> impl Iterator<Item = (usize, &mut T)> {
        // SAFETY: as the caller says.
        (start..end).map(|nth| (nth, unsafe { &mut *self.0.add(nth) }))
    }
}

/// Does `each` with every item, on as many cores as the player has, and goes on once all
/// are done: `jobs::run(&mut self.dots, |nth, dot| ...)`.
///
/// `each` may read anything and write its own item. It may not allocate, nor call the
/// player: that stops the script. Gather what the items came to, and draw it after.
///
/// It has 64 KiB of stack, and needing more stops the script too: keep large arrays in the
/// script, not in `each`.
///
/// It is worth it from about a quarter of a millisecond of work on. To split a grid, make
/// each of its rows an item. Where there is one core to have, all is done on that.
pub fn run<T: Send>(items: &mut [T], each: impl Fn(usize, &mut T) + Sync) {
    let len = items.len();
    let parts = len.min(PARTS);
    let items = Items(items.as_mut_ptr());
    let part = |part: usize| {
        let [start, end] = [part, part + 1].map(|at| at * len / parts);
        // SAFETY: the parts are next to each other within the items, which are borrowed
        // until every part is done.
        for (nth, item) in unsafe { items.part(start, end) } {
            each(nth, item);
        }
    };
    let task = Task(&part);
    TASK.store((&raw const task).cast_mut().cast(), Ordering::Relaxed);
    raw::run(parts as u32);
    // Every job is done, so `task` outlived them.
    TASK.store(std::ptr::null_mut(), Ordering::Relaxed);
}

/// What the player calls for each part.
#[doc(hidden)]
pub fn job(index: u32) {
    // SAFETY: `run` set it, and waits for this with the task.
    if let Some(Task(part)) = unsafe { TASK.load(Ordering::Relaxed).as_ref() } {
        part(index as usize);
    }
}

/// The memory of a script. What hands it out knows nothing of threads, so a job that
/// asks for any stops the script.
struct Memory;

#[global_allocator]
static MEMORY: Memory = Memory;

impl Memory {
    fn check() {
        if !TASK.load(Ordering::Relaxed).is_null() {
            std::process::abort();
        }
    }
}

// SAFETY: it is `System`, or the script stops.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::check();
        // SAFETY: as the caller says.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        Self::check();
        // SAFETY: as the caller says.
        unsafe { System.dealloc(at, layout) }
    }
}
