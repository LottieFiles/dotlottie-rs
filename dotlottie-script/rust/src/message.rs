//! What goes to a [`Worker`](crate::Worker) and back, as bytes.

/// What can be sent to a [`Worker`](crate::Worker) and back: numbers, texts, lists, and with [`message!`]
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

/// Makes structs that can be sent to a [`Worker`](crate::Worker), or back.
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
