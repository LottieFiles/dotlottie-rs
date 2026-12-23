//! What people do: each event as it comes, and what is held, which is made of those.

use std::cell::Cell;

use crate::raw::dotlottie::script::device;
use crate::{Point, Rect};

pub use device::Event;

// What an `Event` is of.
pub const POINTER_MOVE: u8 = 1;
pub const POINTER_DOWN: u8 = 2;
pub const POINTER_UP: u8 = 3;
/// The mouse left the canvas.
pub const POINTER_LEAVE: u8 = 4;
/// The system took the finger over, so it was no click.
pub const POINTER_CANCEL: u8 = 5;
pub const WHEEL: u8 = 6;
pub const KEY_DOWN: u8 = 7;
pub const KEY_UP: u8 = 8;
pub const TEXT: u8 = 9;
/// The app lost the focus: nothing is held any more.
pub const BLUR: u8 = 10;

// The bits of what an `Event` has as `modifiers`.
pub const SHIFT: u8 = 1;
pub const CONTROL: u8 = 2;
pub const ALT: u8 = 4;
pub const META: u8 = 8;
/// The key was down already, and is held.
pub const REPEAT: u8 = 16;

/// All that happened since the last `update`, the oldest first. It can be gone through
/// more than once.
pub fn events() -> impl Iterator<Item = Event> {
    (0..).map_while(device::event_at)
}

/// The part of the stage that the canvas shows, which can be more than all of it.
pub fn viewport() -> Rect {
    device::viewport()
}

/// A key, by where it is on a US keyboard. Its number is what an [`Event`] has as `code`,
/// which is also how to tell one that is not here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
#[rustfmt::skip]
pub enum Key {
    A = 4, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    Enter, Escape, Backspace, Tab, Space, Minus, Equal, BracketLeft, BracketRight, Backslash,
    Semicolon = 51, Quote, Backquote, Comma, Period, Slash, CapsLock,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Insert = 73, Home, PageUp, Delete, End, PageDown, Right, Left, Down, Up,
    ControlLeft = 224, ShiftLeft, AltLeft, MetaLeft, ControlRight, ShiftRight, AltRight, MetaRight,
}

/// The mouse or a finger, as it is now.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    /// 0 for the mouse. A finger has the same from when it is put down until it is lifted.
    pub id: u16,
    /// Where it is on the stage, or was last.
    pub position: Point,
    /// Whether it is over the canvas. A finger is while it is down.
    pub over: bool,
    /// Whether the left button is held, or the finger is down.
    pub down: bool,
    /// Whether it went down since the last `update`.
    pub pressed: bool,
    /// Whether it went up since then. It does not if the system takes a finger over or the
    /// app loses the focus: then it is only not `down` any more.
    pub released: bool,
}

/// The mouse, or the first finger that is put down: whichever was used last.
pub fn pointer() -> Pointer {
    HELD.with(|held| held.pointer(held.first.get()))
}

/// All that are over the canvas, and those that were lifted since the last `update`.
pub fn pointers() -> impl Iterator<Item = Pointer> {
    (0..POINTERS)
        .map(|nth| HELD.with(|held| held.pointer(nth)))
        .filter(|pointer| pointer.over || pointer.released)
}

/// Whether the key is held.
pub fn key_down(key: Key) -> bool {
    HELD.with(|held| has(&held.down, key as u32))
}

/// Whether it went down since the last `update`.
pub fn key_pressed(key: Key) -> bool {
    HELD.with(|held| has(&held.pressed, key as u32))
}

/// Whether it went up since the last `update`. It does not if the app loses the focus.
pub fn key_released(key: Key) -> bool {
    HELD.with(|held| has(&held.released, key as u32))
}

/// The mouse and as many fingers as there may be.
const POINTERS: usize = 17;

/// A bit for each key there is a number of.
type Keys = [u32; 8];

fn has(keys: &Cell<Keys>, code: u32) -> bool {
    keys.get()
        .get(code as usize / 32)
        .is_some_and(|keys| keys >> (code % 32) & 1 == 1)
}

fn set(keys: &Cell<Keys>, code: u32, is_in: bool) {
    let mut all = keys.get();
    if let Some(keys) = all.get_mut(code as usize / 32) {
        let bit = 1 << (code % 32);
        *keys = if is_in { *keys | bit } else { *keys & !bit };
    }
    keys.set(all);
}

/// In cells, so that asking writes nothing: the threads of [`crate::parallel`] may all ask
/// at once, and have the same memory.
struct Held {
    down: Cell<Keys>,
    pressed: Cell<Keys>,
    released: Cell<Keys>,
    /// Without their ids, which are where they are.
    pointers: [Cell<Pointer>; POINTERS],
    /// Which of them [`pointer`] is.
    first: Cell<usize>,
    /// Whether anything went down or up since the last `update`.
    has_changed: Cell<bool>,
}

thread_local! {
    static HELD: Held = const { Held::new() };
}

/// Goes through what is new. [`crate::export!`] calls it before each `update`.
#[doc(hidden)]
pub fn step() {
    HELD.with(|held| held.step(events()));
}

impl Held {
    const fn new() -> Self {
        const NONE: Keys = [0; 8];

        Self {
            down: Cell::new(NONE),
            pressed: Cell::new(NONE),
            released: Cell::new(NONE),
            pointers: [const {
                Cell::new(Pointer {
                    id: 0,
                    position: Point { x: 0.0, y: 0.0 },
                    over: false,
                    down: false,
                    pressed: false,
                    released: false,
                })
            }; POINTERS],
            first: Cell::new(0),
            has_changed: Cell::new(false),
        }
    }

    fn pointer(&self, nth: usize) -> Pointer {
        Pointer {
            id: nth as u16,
            ..self.pointers[nth].get()
        }
    }

    fn step(&self, events: impl Iterator<Item = Event>) {
        if self.has_changed.take() {
            self.pressed.take();
            self.released.take();
            for pointer in &self.pointers {
                pointer.set(Pointer {
                    pressed: false,
                    released: false,
                    ..pointer.get()
                });
            }
        }
        for event in events {
            self.take(&event);
        }
    }

    fn take(&self, event: &Event) {
        match event.kind {
            POINTER_MOVE..=WHEEL => self.point(event),
            KEY_DOWN => {
                self.has_changed.set(true);
                if !has(&self.down, event.code) {
                    set(&self.pressed, event.code, true);
                }
                set(&self.down, event.code, true);
            }
            KEY_UP => {
                self.has_changed.set(true);
                if has(&self.down, event.code) {
                    set(&self.released, event.code, true);
                }
                set(&self.down, event.code, false);
            }
            BLUR => {
                self.down.take();
                for (nth, pointer) in self.pointers.iter().enumerate() {
                    let was = pointer.get();
                    pointer.set(Pointer {
                        down: false,
                        over: was.over && nth == 0,
                        ..was
                    });
                }
            }
            _ => {}
        }
    }

    fn point(&self, event: &Event) {
        let nth = usize::from(event.pointer);
        let Some(cell) = self.pointers.get(nth) else {
            return;
        };
        let is_mouse = nth == 0;
        let is_alone = || !self.pointers[1..].iter().any(|finger| finger.get().down);
        if is_mouse || event.kind == POINTER_DOWN && is_alone() {
            self.first.set(nth);
        }
        let mut pointer = cell.get();
        pointer.position = Point {
            x: event.x,
            y: event.y,
        };
        pointer.over = true;
        match event.kind {
            // Only the left button: the others are for who asks for events.
            POINTER_DOWN if event.code == 0 => {
                (pointer.down, pointer.pressed) = (true, true);
                self.has_changed.set(true);
            }
            POINTER_UP if event.code == 0 => {
                pointer.released |= pointer.down;
                pointer.down = false;
                pointer.over = is_mouse;
                self.has_changed.set(true);
            }
            POINTER_LEAVE => pointer.over = false,
            POINTER_CANCEL => (pointer.down, pointer.over) = (false, false),
            _ => {}
        }
        cell.set(pointer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: u8, pointer: u16, code: u32) -> Event {
        Event {
            kind,
            modifiers: 0,
            pointer,
            code,
            x: 1.0,
            y: 2.0,
            dx: 0.0,
            dy: 0.0,
            pressure: 0.0,
            age: 0.0,
        }
    }

    /// Whether it is down, pressed and released.
    fn of(pointer: &Pointer) -> [bool; 3] {
        [pointer.down, pointer.pressed, pointer.released]
    }

    #[test]
    fn a_key_is_pressed_once_and_held_until_it_goes_up() {
        let a = Key::A as u32;
        let state = |held: &Held| [&held.down, &held.pressed, &held.released].map(|of| has(of, a));
        let held = Held::new();
        held.step([event(KEY_DOWN, 0, a)].into_iter());
        assert_eq!(state(&held), [true, true, false]);
        held.step([event(KEY_DOWN, 0, a)].into_iter());
        assert_eq!(state(&held), [true, false, false]);
        held.step([event(KEY_UP, 0, a)].into_iter());
        assert_eq!(state(&held), [false, false, true]);
        // A tap shorter than a frame is not missed.
        held.step([event(KEY_DOWN, 0, a), event(KEY_UP, 0, a)].into_iter());
        assert_eq!(state(&held), [false, true, true]);
        held.step([event(KEY_DOWN, 0, a), event(BLUR, 0, 0)].into_iter());
        assert_eq!(state(&held), [false, true, false]);
        // It was let go before.
        held.step([event(KEY_UP, 0, a)].into_iter());
        assert_eq!(state(&held), [false; 3]);
        held.step([event(KEY_DOWN, 0, 4_000), event(KEY_UP, 0, u32::MAX)].into_iter());
        assert_eq!(state(&held), [false; 3]);
    }

    #[test]
    fn the_pointer_is_the_mouse_or_the_first_finger() {
        let held = Held::new();
        held.step([event(POINTER_MOVE, 0, 0), event(POINTER_DOWN, 0, 2)].into_iter());
        // The right button is not what a click is.
        assert_eq!((held.first.get(), of(&held.pointer(0))), (0, [false; 3]));
        assert!(held.pointer(0).over);
        held.step([event(POINTER_DOWN, 1, 0), event(POINTER_DOWN, 2, 0)].into_iter());
        assert_eq!(
            (held.first.get(), of(&held.pointer(1))),
            (1, [true, true, false])
        );
        held.step([event(POINTER_UP, 1, 0)].into_iter());
        assert_eq!(
            (held.first.get(), of(&held.pointer(1))),
            (1, [false, false, true])
        );
        assert!(!held.pointer(1).over && held.pointer(2).down);
        held.step([event(POINTER_CANCEL, 2, 0), event(POINTER_LEAVE, 0, 0)].into_iter());
        assert_eq!((held.first.get(), of(&held.pointer(2))), (0, [false; 3]));
        assert!(!held.pointers.iter().any(|pointer| pointer.get().over));
    }

    #[test]
    fn keys_have_the_numbers_of_the_usb_page() {
        for (key, code) in [
            (Key::Z, 29),
            (Key::Digit0, 39),
            (Key::Space, 44),
            (Key::Backslash, 49),
            (Key::CapsLock, 57),
            (Key::F12, 69),
            (Key::Right, 79),
            (Key::Up, 82),
            (Key::MetaRight, 231),
        ] {
            assert_eq!(key as u32, code, "{key:?}");
        }
    }
}
