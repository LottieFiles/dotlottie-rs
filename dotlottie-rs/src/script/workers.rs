use std::collections::VecDeque;

use super::runtime::workers::{len, Message, Worker};
pub(crate) use super::runtime::Program;
use super::ScriptError;
use crate::script::scene::Refused;

const MAX_WORKERS: usize = 16;
const FRAMES: i32 = 4;
pub(super) const MAX_LEN: usize = 16 << 20;
pub(super) const MAX_HELD: usize = 64 << 20;
pub(super) const MAX_WAITING: usize = 1024;

pub(super) const TOO_LONG: Refused = "a message of more than 16 MiB";
pub(super) const TOO_MANY: Refused = "more messages than a worker may have waiting";
pub(super) const TOO_MANY_ANSWERS: Refused = "more answers than may wait to be taken";
pub(super) const APART: Refused = "what a worker may not call";
const NONE: Refused = "a worker that was dropped";

#[derive(Clone, Copy, Default)]
pub(super) struct Held {
    count: usize,
    bytes: usize,
}

impl Held {
    pub(super) fn add(&mut self, len: usize, why: Refused) -> Result<(), Refused> {
        if len > MAX_LEN {
            return Err(TOO_LONG);
        }
        if self.count >= MAX_WAITING || self.bytes + len > MAX_HELD {
            return Err(why);
        }
        self.count += 1;
        self.bytes += len;

        Ok(())
    }

    pub(super) fn remove(&mut self, len: usize) {
        self.count = self.count.saturating_sub(1);
        self.bytes = self.bytes.saturating_sub(len);
    }
}

struct One {
    worker: Worker,
    answers: VecDeque<Message>,
    held: Held,
}

#[derive(Default)]
pub(crate) struct Workers {
    all: Vec<Option<One>>,
    limit: i32,
    program: Option<Program>,
}

impl Workers {
    pub(crate) fn have(&mut self, program: Program) {
        self.program = Some(program);
    }

    pub(crate) fn set_fuel(&mut self, of_frame: i32) {
        self.limit = of_frame.saturating_mul(FRAMES);
    }

    pub(crate) fn start(&mut self) -> Result<u32, Refused> {
        let program = self.program.as_ref().ok_or(NONE)?;
        let vacant = self.all.iter().position(Option::is_none);
        let at = vacant.unwrap_or(self.all.len());
        if at == MAX_WORKERS {
            return Err("more than 16 workers");
        }
        let one = Some(One {
            worker: Worker::start(program, self.limit)
                .ok_or("a worker, for which there is no thread")?,
            answers: VecDeque::new(),
            held: Held::default(),
        });
        match self.all.get_mut(at) {
            Some(slot) => *slot = one,
            None => self.all.push(one),
        }

        Ok(at as u32)
    }

    fn one(&mut self, number: u32) -> Result<&mut One, Refused> {
        let one = self.all.get_mut(number as usize);

        one.and_then(Option::as_mut).ok_or(NONE)
    }

    pub(crate) fn post(&mut self, number: u32, message: &[u8]) -> Result<(), Refused> {
        self.one(number)?.worker.post(message)
    }

    pub(crate) fn stop(&mut self, number: u32) {
        if let Some(slot) = self.all.get_mut(number as usize) {
            *slot = None;
        }
    }

    pub(crate) fn collect(&mut self) -> Result<u32, ScriptError> {
        let mut count = 0;
        for one in self.all.iter_mut().flatten() {
            let before = one.answers.len();
            one.worker.collect(&mut one.answers)?;
            for answer in one.answers.iter().skip(before) {
                let added = one.held.add(len(answer), TOO_MANY_ANSWERS);
                added.map_err(ScriptError::Refused)?;
            }
            count += one.answers.len() as u32;
        }

        Ok(count)
    }

    pub(crate) fn next_len(&mut self, number: u32) -> Result<Option<u32>, Refused> {
        let next = self.one(number)?.answers.front();

        Ok(next.map(|answer| len(answer) as u32))
    }

    pub(crate) fn take(&mut self, number: u32) -> Result<Message, Refused> {
        let one = self.one(number)?;
        let answer = one.answers.pop_front().ok_or(NONE)?;
        one.held.remove(len(&answer));

        Ok(answer)
    }
}
