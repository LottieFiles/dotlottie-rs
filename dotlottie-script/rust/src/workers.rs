//! Work that takes longer than a frame.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;

use crate::raw::dotlottie::script::workers;
use crate::{Affine, Point, Rect, Size};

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

    /// Answers a message. It may take as many frames as it likes, up to some two thousand
    /// million instructions.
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

/// What can be sent to a [`Worker`] and back: numbers, texts, lists, and with [`message!`]
/// structs of them. It is copied.
pub trait Message: Sized {
    /// Puts it after what is there.
    fn write(&self, to: &mut Vec<u8>);

    /// Takes what [`Message::write`] put from the start of what is there.
    fn read(from: &mut &[u8]) -> Option<Self>;

    #[doc(hidden)]
    fn write_all(all: &[Self], to: &mut Vec<u8>) {
        for one in all {
            one.write(to);
        }
    }

    #[doc(hidden)]
    fn read_all(from: &mut &[u8], count: usize) -> Option<Vec<Self>> {
        (0..count).map(|_| Self::read(from)).collect()
    }
}

macro_rules! numbers {
    ($($number:ty)*) => {$(
        impl Message for $number {
            fn write(&self, to: &mut Vec<u8>) {
                to.extend_from_slice(&self.to_ne_bytes());
            }

            fn read(from: &mut &[u8]) -> Option<Self> {
                let (bytes, rest) = from.split_first_chunk()?;
                *from = rest;

                Some(Self::from_ne_bytes(*bytes))
            }

            fn write_all(all: &[Self], to: &mut Vec<u8>) {
                // SAFETY: a number has no byte that is not one.
                to.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(all.as_ptr().cast(), size_of_val(all))
                });
            }

            fn read_all(from: &mut &[u8], count: usize) -> Option<Vec<Self>> {
                let len = count.checked_mul(size_of::<Self>())?;
                let (bytes, rest) = from.split_at_checked(len)?;
                *from = rest;
                let mut all = Vec::<Self>::with_capacity(count);
                // SAFETY: there is room for `count`, and any bytes are a number.
                unsafe {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), all.as_mut_ptr().cast(), len);
                    all.set_len(count);
                }

                Some(all)
            }
        }
    )*};
}

numbers! { u8 i8 u16 i16 u32 i32 u64 i64 f32 f64 }

impl Message for bool {
    fn write(&self, to: &mut Vec<u8>) {
        to.push((*self).into());
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        u8::read(from).map(|is| is != 0)
    }
}

impl Message for usize {
    fn write(&self, to: &mut Vec<u8>) {
        (*self as u32).write(to);
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        u32::read(from).map(|number| number as usize)
    }
}

impl Message for () {
    fn write(&self, _: &mut Vec<u8>) {}

    fn read(_: &mut &[u8]) -> Option<Self> {
        Some(())
    }
}

impl<T: Message> Message for Vec<T> {
    fn write(&self, to: &mut Vec<u8>) {
        self.len().write(to);
        T::write_all(self, to);
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        let count = usize::read(from)?;

        T::read_all(from, count)
    }
}

impl Message for String {
    fn write(&self, to: &mut Vec<u8>) {
        self.len().write(to);
        to.extend_from_slice(self.as_bytes());
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        String::from_utf8(Vec::read(from)?).ok()
    }
}

impl<T: Message> Message for Option<T> {
    fn write(&self, to: &mut Vec<u8>) {
        self.is_some().write(to);
        if let Some(it) = self {
            it.write(to);
        }
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        Some(if bool::read(from)? {
            Some(T::read(from)?)
        } else {
            None
        })
    }
}

impl<T: Message, const N: usize> Message for [T; N] {
    fn write(&self, to: &mut Vec<u8>) {
        T::write_all(self, to);
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        T::read_all(from, N)?.try_into().ok()
    }

    fn write_all(all: &[Self], to: &mut Vec<u8>) {
        T::write_all(all.as_flattened(), to);
    }

    fn read_all(from: &mut &[u8], count: usize) -> Option<Vec<Self>> {
        let all = T::read_all(from, count.checked_mul(N)?)?.into_boxed_slice();
        let all = Box::into_raw(all).cast::<[T; N]>();
        // SAFETY: as many arrays are what those are, of the same size and alignment.
        Some(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(all, count)) }.into_vec())
    }
}

macro_rules! tuples {
    ($(($($name:ident)*))*) => {$(
        #[allow(non_snake_case)]
        impl<$($name: Message),*> Message for ($($name,)*) {
            fn write(&self, to: &mut Vec<u8>) {
                let ($($name,)*) = self;
                $($name.write(to);)*
            }

            fn read(from: &mut &[u8]) -> Option<Self> {
                Some(($($name::read(from)?,)*))
            }
        }
    )*};
}

tuples! { (A) (A B) (A B C) (A B C D) }

/// Makes structs that can be sent to a [`Worker`], or back.
///
/// ```
/// use dotlottie_script::*;
///
/// message! {
///     /// Where from, and where to.
///     #[derive(Clone, Debug)]
///     pub struct Find {
///         from: Point,
///         to: Point,
///         names: Vec<String>,
///     }
///
///     struct Found(Vec<Point>, f32);
/// }
/// ```
#[macro_export]
macro_rules! message {
    () => {};
    (
        $(#[$meta:meta])* $vis:vis struct $name:ident {
            $($(#[$of:meta])* $seen:vis $field:ident: $ty:ty),* $(,)?
        } $($more:tt)*
    ) => {
        $(#[$meta])* $vis struct $name { $($(#[$of])* $seen $field: $ty),* }
        $crate::message!(@impl $name { $($field: $ty),* });
        $crate::message!($($more)*);
    };
    (
        $(#[$meta:meta])* $vis:vis struct $name:ident(
            $($seen:vis $ty:ty),* $(,)?
        ); $($more:tt)*
    ) => {
        $(#[$meta])* $vis struct $name($($seen $ty),*);
        $crate::message!(@tuple $name [] [$($ty),*] 0 1 2 3 4 5 6 7);
        $crate::message!($($more)*);
    };
    (@tuple $name:ident [$($done:tt)*] [$ty:ty $(, $rest:ty)*] $nth:tt $($next:tt)*) => {
        $crate::message!(@tuple $name [$($done)* $nth: $ty,] [$($rest),*] $($next)*);
    };
    (@tuple $name:ident [$($nth:tt: $ty:ty,)*] [] $($next:tt)*) => {
        $crate::message!(@impl $name { $($nth: $ty),* });
    };
    (@impl $name:ty { $($field:tt: $ty:ty),* }) => {
        impl $crate::Message for $name {
            #[allow(unused_variables)]
            fn write(&self, to: &mut ::std::vec::Vec<u8>) {
                $($crate::Message::write(&self.$field, to);)*
            }

            #[allow(unused_variables)]
            fn read(from: &mut &[u8]) -> ::std::option::Option<Self> {
                ::std::option::Option::Some(Self {
                    $($field: <$ty as $crate::Message>::read(from)?),*
                })
            }
        }
    };
}

message!(@impl Point { x: f32, y: f32 });
message!(@impl Size { width: f32, height: f32 });
message!(@impl Rect { x: f32, y: f32, width: f32, height: f32 });
message!(@impl Affine { a: f32, b: f32, c: f32, d: f32, tx: f32, ty: f32 });
