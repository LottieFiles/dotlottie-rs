use alloc::vec::Vec;

use crate::sys;

const NONE: u32 = u32::MAX;

/// Another instance of this script on its own thread, for work too heavy to
/// do between two frames. It shares nothing with the script that started it:
/// jobs and answers are copied bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Worker(u32);

impl Worker {
    /// How many workers can run at once on this device; 0 when there are none.
    pub fn available() -> u32 {
        unsafe { sys::worker_count() }
    }

    pub fn spawn() -> Option<Self> {
        let worker = unsafe { sys::worker_spawn() };
        (worker != NONE).then_some(Self(worker))
    }

    /// Queues a job. Returns `false` when the worker is gone or has too many
    /// jobs waiting.
    pub fn post(self, job: &[u8]) -> bool {
        unsafe { sys::worker_post(self.0, job.as_ptr(), job.len()) == 0 }
    }

    /// Ends the worker after the job it is running.
    pub fn destroy(self) {
        unsafe { sys::worker_destroy(self.0) };
    }

    pub const fn id(self) -> u32 {
        self.0
    }

    #[doc(hidden)]
    pub const fn from_id(id: u32) -> Self {
        Self(id)
    }
}

/// What a worker runs. Its state is made on the worker's first job and kept
/// between jobs. A worker has no scene: it computes and answers.
pub trait Work: Sized + 'static {
    fn init() -> Self;

    /// Does one job and writes the answer for the script that posted it.
    fn work(&mut self, job: &[u8], reply: &mut Vec<u8>);
}
