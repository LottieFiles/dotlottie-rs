//! Work that takes longer than a frame.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;

use crate::raw::dotlottie::script::workers;
use crate::{Affine, Message, Point, Rect, Size};

/// What a [`Worker`] does. It is made in the worker, before its first message, and stays
/// there until the worker is dropped: what it has loaded or found is there for the next.
///
/// ```
/// use dotlottie_script::*;
///
/// message! {
///     struct Find { from: [u32; 2], to: [u32; 2] }
/// }
///
/// #[derive(Default)]
/// struct Finder {
///     known: Vec<Vec<[u32; 2]>>,
/// }
///
/// impl Work for Finder {
///     type Message = Find;
///     type Answer = Vec<[u32; 2]>;
///
///     fn message(&mut self, find: Find) -> Vec<[u32; 2]> {
///         vec![find.from, find.to]
///     }
/// }
/// ```
///
/// It is on a thread of its own, in a memory of its own: it sees nothing that the script
/// made, and may call none of what draws, plays or reads: that stops the script. Of
/// `static`s it has others than the script.
pub trait Work: Default + 'static {
    /// What the script sends.
    type Message: Message;
    /// And what it is answered.
    type Answer: Message;

    /// Answers a message. It may take as many frames as it likes, up to some
    /// seventeen thousand million instructions.
    fn message(&mut self, message: Self::Message) -> Self::Answer;
}

/// Has a [`Work`] done while frames go on:
///
/// ```
/// # use dotlottie_script::*;
/// # #[derive(Default)] struct Finder;
/// # impl Work for Finder {
/// #     type Message = u32;
/// #     type Answer = Vec<f32>;
/// #     fn message(&mut self, _: u32) -> Vec<f32> { Vec::new() }
/// # }
/// # struct Game { finder: Worker<Finder>, way: Vec<f32> }
/// # impl Game { fn update(&mut self, level: u32) {
/// // Only when the last is answered, so that none wait on a slow device:
/// if !self.finder.is_busy() {
///     self.finder.post(&level);
/// }
/// if let Some(way) = self.finder.poll() {
///     self.way = way;
/// }
/// # } }
/// ```
///
/// It is made once and kept, in `init` say. The messages of one are answered one after the
/// other, in order, and those of several at the same time, on as many cores as there are.
/// On which frame differs from one device to another. A script may have 16.
pub struct Worker<W> {
    raw: workers::Worker,
    /// How many messages are not answered yet, or their answers not taken.
    waits: Cell<u32>,
    work: PhantomData<fn() -> W>,
}

impl<W: Work> Worker<W> {
    pub fn new() -> Self {
        Self {
            raw: workers::Worker::new(),
            waits: Cell::new(0),
            work: PhantomData,
        }
    }

    /// Sends it a message, of up to 16 MiB. Up to 1,024 may wait to be answered.
    pub fn post(&self, message: &W::Message) {
        let mut bytes = Vec::new();
        (answer::<W> as Handle as usize as u32).write(&mut bytes);
        message.write(&mut bytes);
        self.raw.post(&bytes);
        self.waits.set(self.waits.get() + 1);
    }

    /// The answer to the first message whose answer was not taken yet, if there is one.
    /// What is answered while a frame runs is there in the next.
    pub fn poll(&self) -> Option<W::Answer> {
        if !self.is_busy() {
            return None;
        }
        let bytes = self.raw.poll()?;
        self.waits.set(self.waits.get() - 1);

        Some(W::Answer::read(&mut &bytes[..]).expect(UNREAD))
    }

    /// Whether there is a message whose answer was not taken yet.
    pub fn is_busy(&self) -> bool {
        self.waits.get() != 0
    }
}

impl<W: Work> Default for Worker<W> {
    fn default() -> Self {
        Self::new()
    }
}

/// What a message starts with: what is to answer the rest of it. A function has the same
/// number in the worker, which is of the same module.
type Handle = fn(&[u8]) -> Vec<u8>;

/// What is wrong with a [`Message`] that an app wrote itself.
const UNREAD: &str = "a message does not read what it wrote";

fn answer<W: Work>(mut message: &[u8]) -> Vec<u8> {
    thread_local! {
        /// The one there is in a worker.
        static WORK: RefCell<Option<Box<dyn Any>>> = const { RefCell::new(None) };
    }

    let message = W::Message::read(&mut message).expect(UNREAD);
    WORK.with_borrow_mut(|work| {
        let work = work.get_or_insert_with(|| Box::new(W::default()));
        let mut bytes = Vec::new();
        // A worker is only sent what is for the one it was made as.
        if let Some(work) = work.downcast_mut::<W>() {
            work.message(message).write(&mut bytes);
        }

        bytes
    })
}

/// What the player calls in the worker.
#[doc(hidden)]
pub fn message(bytes: Vec<u8>) {
    let mut bytes = &bytes[..];
    let Some(handle) = u32::read(&mut bytes) else {
        return;
    };
    // SAFETY: `post` wrote it, in another copy of this module.
    let handle: Handle = unsafe { std::mem::transmute(handle as usize) };
    workers::answer(&handle(bytes));
}

crate::message!(@impl Point { x: f32, y: f32 });
crate::message!(@impl Size { width: f32, height: f32 });
crate::message!(@impl Rect { x: f32, y: f32, width: f32, height: f32 });
crate::message!(@impl Affine { a: f32, b: f32, c: f32, d: f32, tx: f32, ty: f32 });
