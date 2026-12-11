//! Workers as threads, each interpreting its own instance of the script.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};

use wasmi::{Engine, Linker, Module};

use super::host::Host;
use super::interpreter::{classify, link, new_store};
use super::{Error, Limits, Reply};
use crate::scene;

const PENDING_JOBS: usize = 64;

// What a worker thread needs to make its own instance of the script.
#[derive(Clone)]
struct Seed {
    engine: Engine,
    module: Module,
    limits: Limits,
}

struct Worker {
    jobs: SyncSender<Vec<u8>>,
    replies: Receiver<Reply>,
}

/// The workers of one script. Dropping it lets each finish its job and end.
pub(super) struct Workers {
    seed: Option<Seed>,
    workers: Vec<Option<Worker>>,
}

impl Workers {
    pub(super) fn new(engine: Engine, module: Module, limits: Limits) -> Self {
        Self {
            seed: Some(Seed {
                engine,
                module,
                limits,
            }),
            workers: Vec::new(),
        }
    }

    pub(super) fn none() -> Self {
        Self {
            seed: None,
            workers: Vec::new(),
        }
    }

    fn limit(&self) -> u32 {
        self.seed.as_ref().map_or(0, |seed| seed.limits.workers)
    }

    pub(super) fn available(&self) -> u32 {
        let spare = std::thread::available_parallelism().map_or(1, |n| n.get()) - 1;
        (spare as u32).min(self.limit())
    }

    pub(super) fn spawn(&mut self) -> Option<u32> {
        let seed = self.seed.clone()?;
        let live = self.workers.iter().flatten().count() as u32;
        if live >= self.limit() {
            return None;
        }
        let (jobs, inbox) = mpsc::sync_channel(PENDING_JOBS);
        let (outbox, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("dotlottie-script-worker".into())
            .spawn(move || run_worker(&seed, &inbox, &outbox))
            .ok()?;
        let worker = Some(Worker { jobs, replies });
        match self.workers.iter().position(Option::is_none) {
            Some(index) => {
                self.workers[index] = worker;
                Some(index as u32)
            }
            None => {
                self.workers.push(worker);
                Some(self.workers.len() as u32 - 1)
            }
        }
    }

    pub(super) fn post(&mut self, worker: u32, job: &[u8]) -> scene::Result<()> {
        let slot = self
            .workers
            .get(worker as usize)
            .and_then(Option::as_ref)
            .ok_or(scene::Error::InvalidArgument)?;
        match slot.jobs.try_send(job.to_vec()) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(scene::Error::LimitReached),
            Err(TrySendError::Disconnected(_)) => Err(scene::Error::InvalidArgument),
        }
    }

    pub(super) fn destroy(&mut self, worker: u32) -> scene::Result<()> {
        self.workers
            .get_mut(worker as usize)
            .and_then(Option::take)
            .map(drop)
            .ok_or(scene::Error::InvalidArgument)
    }

    /// The next answer of any worker. One that stopped is gone from here on.
    pub(super) fn poll(&mut self) -> Option<(u32, Reply)> {
        for (index, slot) in self.workers.iter_mut().enumerate() {
            let Some(reply) = slot
                .as_ref()
                .and_then(|worker| worker.replies.try_recv().ok())
            else {
                continue;
            };
            if matches!(reply, Reply::Stopped(_)) {
                *slot = None;
            }
            return Some((index as u32, reply));
        }
        None
    }
}

fn run_worker(seed: &Seed, jobs: &Receiver<Vec<u8>>, replies: &mpsc::Sender<Reply>) {
    let fuel = seed.limits.worker_fuel;
    let started: Result<_, Error> = (|| {
        let mut linker = Linker::new(&seed.engine);
        link(&mut linker).map_err(|_| Error::InvalidModule)?;
        let mut store = new_store(&seed.engine, Host::for_worker(), seed.limits.memory, fuel)?;
        let instance = linker
            .instantiate_and_start(&mut store, &seed.module)
            .map_err(|error| classify(&error))?;
        store.data_mut().memory = instance.get_memory(&store, "memory");
        let work = instance
            .get_typed_func::<u32, ()>(&store, "dl_work")
            .map_err(|_| Error::UnknownImport)?;
        Ok((store, work))
    })();
    let (mut store, work) = match started {
        Ok(started) => started,
        Err(error) => {
            let _ = replies.send(Reply::Stopped(error.to_string()));
            return;
        }
    };

    while let Ok(job) = jobs.recv() {
        store.data_mut().host.set_inbox(&job);
        let result = store
            .set_fuel(fuel)
            .and_then(|()| work.call(&mut store, job.len() as u32));
        let answers = store.data_mut().host.replies.take().unwrap_or_default();
        store.data_mut().host.replies = Some(Vec::new());
        for answer in answers {
            if replies.send(Reply::Message(answer)).is_err() {
                return;
            }
        }
        if let Err(error) = result {
            let _ = replies.send(Reply::Stopped(classify(&error).to_string()));
            return;
        }
    }
}
