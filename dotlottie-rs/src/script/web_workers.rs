//! Workers as Web Workers, each running the script in the browser's engine.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{Array, Reflect, Uint8Array, WebAssembly};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::Reply;
use crate::scene;

/// What a Web Worker runs: an instance of the script that has no scene. It
/// answers every function of the scene with -1, the code of a missing node.
/// `FUEL` stands for the name of the budget's export.
const WORKER: &str = r#"
let work, memory, fuel, budget, inbox = new Uint8Array(0), replies = [], error = 0;
const own = {
  last_error() { const last = error; error = 0; return last; },
  message(ptr, capacity) {
    const length = Math.min(capacity, inbox.length);
    new Uint8Array(memory.buffer, ptr, length).set(inbox.subarray(0, length));
    return length;
  },
  worker_reply(ptr, length) {
    replies.push(new Uint8Array(memory.buffer).slice(ptr, ptr + length));
    return 0;
  },
  log(ptr, length) {
    console.log(new TextDecoder().decode(new Uint8Array(memory.buffer).slice(ptr, ptr + length)));
  },
  worker_count() { return 0; },
};
onmessage = ({ data }) => {
  let failure;
  try {
    if (Array.isArray(data)) {
      const imports = {};
      for (const { module, name } of WebAssembly.Module.imports(data[0])) {
        if (module === "dotlottie") imports[name] = own[name] || (() => { error = -1; return -1; });
      }
      const { exports } = new WebAssembly.Instance(data[0], { dotlottie: imports });
      memory = exports.memory;
      work = exports.dl_work;
      fuel = exports.FUEL;
      budget = BigInt(Math.floor(data[1]));
      if (!work) throw new Error("the script has no dl_work");
      return;
    }
    inbox = new Uint8Array(data);
    replies = [];
    fuel.value = budget;
    work(inbox.length);
  } catch (thrown) {
    failure = fuel && fuel.value < 0n ? "the script used up its instruction budget" : String(thrown);
  }
  for (const reply of replies) postMessage(reply.buffer, [reply.buffer]);
  replies = [];
  if (failure !== undefined) {
    postMessage(failure);
    close();
  }
};
"#;

type Inbox = Rc<RefCell<VecDeque<(u32, Reply)>>>;

struct Worker {
    worker: web_sys::Worker,
    // Dropped with the worker, after which no reply can arrive.
    _receive: Closure<dyn FnMut(web_sys::MessageEvent)>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.terminate();
    }
}

/// The workers of one script: Web Workers running the same module.
pub(super) struct Workers {
    module: WebAssembly::Module,
    // What a worker may spend on one job.
    fuel: u64,
    limit: u32,
    workers: Vec<Option<Worker>>,
    inbox: Inbox,
}

impl Workers {
    pub(super) fn for_module(module: WebAssembly::Module, limit: u32, fuel: u64) -> Self {
        Self {
            module,
            fuel,
            limit,
            workers: Vec::new(),
            inbox: Inbox::default(),
        }
    }

    /// The next answer of any worker. One that stopped is gone from here on.
    pub(super) fn poll(&mut self) -> Option<(u32, Reply)> {
        let (worker, reply) = self.inbox.borrow_mut().pop_front()?;
        if matches!(reply, Reply::Stopped(_)) {
            if let Some(slot) = self.workers.get_mut(worker as usize) {
                *slot = None;
            }
        }
        Some((worker, reply))
    }

    pub(super) fn available(&self) -> u32 {
        let global = js_sys::global();
        let get = |object: &JsValue, key: &str| Reflect::get(object, &JsValue::from_str(key)).ok();
        if get(&global, "Worker").is_none_or(|worker| worker.is_undefined()) {
            return 0;
        }
        let threads = get(&global, "navigator")
            .and_then(|navigator| get(&navigator, "hardwareConcurrency"))
            .and_then(|threads| threads.as_f64())
            .unwrap_or(1.0);
        (threads as u32).saturating_sub(1).min(self.limit)
    }

    fn start(&self, index: u32) -> Option<Worker> {
        let source = WORKER.replace("FUEL", super::meter::FUEL);
        let source = Array::of1(&JsValue::from_str(&source));
        let kind = web_sys::BlobPropertyBag::new();
        kind.set_type("text/javascript");
        let blob = web_sys::Blob::new_with_str_sequence_and_options(&source, &kind).ok()?;
        let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
        let worker = web_sys::Worker::new(&url);
        let _ = web_sys::Url::revoke_object_url(&url);
        let worker = worker.ok()?;

        let inbox = Rc::clone(&self.inbox);
        let receive = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |event: web_sys::MessageEvent| {
                let data = event.data();
                let reply = match data.as_string() {
                    Some(failure) => Reply::Stopped(failure),
                    None => Reply::Message(Uint8Array::new(&data).to_vec()),
                };
                inbox.borrow_mut().push_back((index, reply));
            },
        );
        worker.set_onmessage(Some(receive.as_ref().unchecked_ref()));
        let start = Array::of2(&self.module, &JsValue::from_f64(self.fuel as f64));
        worker.post_message(&start).ok()?;
        Some(Worker {
            worker,
            _receive: receive,
        })
    }

    pub(super) fn spawn(&mut self) -> Option<u32> {
        let live = self.workers.iter().flatten().count() as u32;
        if live >= self.limit {
            return None;
        }
        let index = self
            .workers
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.workers.len());
        let worker = self.start(index as u32)?;
        if index == self.workers.len() {
            self.workers.push(None);
        }
        self.workers[index] = Some(worker);
        Some(index as u32)
    }

    pub(super) fn post(&mut self, worker: u32, job: &[u8]) -> scene::Result<()> {
        let slot = self
            .workers
            .get(worker as usize)
            .and_then(Option::as_ref)
            .ok_or(scene::Error::InvalidArgument)?;
        let job = Uint8Array::from(job).buffer();
        slot.worker
            .post_message_with_transfer(&job, &Array::of1(&job))
            .map_err(|_| scene::Error::InvalidArgument)
    }

    pub(super) fn destroy(&mut self, worker: u32) -> scene::Result<()> {
        self.workers
            .get_mut(worker as usize)
            .and_then(Option::take)
            .map(drop)
            .ok_or(scene::Error::InvalidArgument)?;
        self.inbox.borrow_mut().retain(|(from, _)| *from != worker);
        Ok(())
    }
}
