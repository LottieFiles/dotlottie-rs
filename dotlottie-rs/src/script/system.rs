//! What a script cannot find out by itself, as it has no WASI: a log, the time of day and a
//! number to start random ones from.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::CString;
use std::rc::Rc;

/// The most lines that wait for the app to take them.
const MAX_LINES: usize = 256;
/// The most bytes of a line.
const MAX_LINE: usize = 1024;

/// What scripts logged and the app has not taken yet. The player has it as well as its
/// script, so that what one said before it failed is there after.
#[derive(Clone, Default)]
pub(crate) struct Log(Rc<RefCell<VecDeque<CString>>>);

impl Log {
    /// How many bytes [`Self::add`] is to be given of a line that long.
    pub(super) fn needs(len: u32) -> u32 {
        // One more than it keeps, to tell where it may be cut.
        len.min(MAX_LINE as u32 + 1)
    }

    /// Adds a line, cut if it is long, in place of the oldest if there are many. What is no
    /// text is not a reason to stop a script that is being looked into.
    pub(super) fn add(&self, line: &[u8]) {
        let mut end = line.len();
        if end > MAX_LINE {
            let starts = |at: &usize| line[*at] & 0b1100_0000 != 0b1000_0000;
            end = (MAX_LINE - 3..=MAX_LINE).rfind(starts).unwrap_or(MAX_LINE);
        }
        let line = String::from_utf8_lossy(&line[..end]).replace('\0', "");
        let mut lines = self.0.borrow_mut();
        if lines.len() == MAX_LINES {
            lines.pop_front();
        }
        lines.push_back(CString::new(line).unwrap_or_default());
    }

    /// Takes the oldest line.
    pub(crate) fn take(&self) -> Option<CString> {
        self.0.borrow_mut().pop_front()
    }
}

/// The time of day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Time {
    /// Whole seconds since 1970 began, in UTC.
    pub(super) seconds: u32,
    /// And what there is of the next.
    pub(super) fraction: f32,
    /// How many seconds the clock on the wall is ahead of UTC.
    pub(super) offset: i32,
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn now() -> Time {
    use std::time::{SystemTime, UNIX_EPOCH};

    // A clock that is set to before 1970 is taken for one that does not run.
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default();
    let seconds = since.as_secs();

    Time {
        seconds: seconds as u32,
        // Of nanoseconds, the most would be 1 as an `f32`.
        fraction: since.subsec_micros() as f32 / 1e6,
        offset: wall(seconds as libc::time_t).map_or(0, |wall| offset(seconds, wall)),
    }
}

/// The day of the week, the hour, the minute and the second on the wall. Which day it is there
/// is all that is needed of the date, as no place is a day from UTC.
#[cfg(not(target_arch = "wasm32"))]
fn wall(seconds: libc::time_t) -> Option<[i32; 4]> {
    let mut wall = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: both are there to be read and written, and all zeros is a `tm`.
    let wall = unsafe {
        #[cfg(windows)]
        let is_known = libc::localtime_s(wall.as_mut_ptr(), &seconds) == 0;
        #[cfg(not(windows))]
        let is_known = !libc::localtime_r(&seconds, wall.as_mut_ptr()).is_null();

        is_known.then(|| wall.assume_init())?
    };

    Some([wall.tm_wday, wall.tm_hour, wall.tm_min, wall.tm_sec])
}

/// How far ahead of UTC a clock is that shows `wall` that many seconds after 1970 began.
#[cfg(not(target_arch = "wasm32"))]
fn offset(seconds: u64, [day, hour, minute, second]: [i32; 4]) -> i32 {
    const DAY: u64 = 24 * 60 * 60;

    // It was a Thursday.
    let utc_day = ((seconds / DAY + 4) % 7) as i32;
    let days = (day - utc_day + 7 + 3) % 7 - 3;

    days * DAY as i32 + (hour * 60 + minute) * 60 + second - (seconds % DAY) as i32
}

#[cfg(target_arch = "wasm32")]
pub(super) fn now() -> Time {
    let millis = js_sys::Date::now().max(0.0);
    let date = js_sys::Date::new(&millis.into());

    Time {
        seconds: (millis / 1e3) as u32,
        fraction: ((millis % 1e3) / 1e3) as f32,
        // In minutes, and how far it is behind.
        offset: -(date.get_timezone_offset() * 60.0) as i32,
    }
}

/// A number that is another each time.
pub(crate) fn random() -> u32 {
    #[cfg(target_arch = "wasm32")]
    return (js_sys::Math::random() * 4_294_967_296.0) as u32;

    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::{BuildHasher, Hasher, RandomState};

        // Each has keys of its own, the first of which the system made at random.
        RandomState::new().build_hasher().finish() as u32
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_where_a_letter_ends() {
        let log = Log::default();
        let line = |line: &str| {
            log.add(&line.as_bytes()[..Log::needs(line.len() as u32) as usize]);
            log.take().unwrap().into_string().unwrap()
        };
        let a = |count| "a".repeat(count);
        assert_eq!(line(""), "");
        assert_eq!(line(&a(1024)), a(1024));
        assert_eq!(line(&a(1025)), a(1024));
        assert_eq!(line(&(a(1022) + "é")), a(1022) + "é");
        assert_eq!(line(&(a(1023) + "é")), a(1023));
        for before in 1021..1024 {
            assert_eq!(line(&(a(before) + "🙂🙂")), a(before));
        }
        assert_eq!(line(&(a(1020) + "🙂🙂")), a(1020) + "🙂");
        // Neither ends it, nor stops the script.
        log.add(b"a\0b\xFF");
        assert_eq!(log.take().unwrap().to_str(), Ok("ab\u{FFFD}"));
        log.add(&[0x80; 1025]);
        assert!(log.take().is_some());
    }

    #[test]
    fn the_last_lines_are_kept() {
        let log = Log::default();
        for nth in 0..300 {
            log.add(nth.to_string().as_bytes());
        }
        let lines = std::iter::from_fn(|| log.take()).map(|line| line.into_string().unwrap());
        let expected: Vec<_> = (44..300).map(|nth| nth.to_string()).collect();
        assert_eq!(lines.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_clock_is_as_far_from_utc_as_it_shows() {
        const HOUR: i32 = 3600;
        // 2026-12-24, a Thursday, at 23:30 in UTC.
        let late = 1_798_155_000;
        let early = late - 23 * 3600;
        for (seconds, wall, hours) in [
            (late, [4, 23, 30, 0], 0.0),
            (late, [5, 0, 30, 0], 1.0),
            (late, [5, 5, 0, 0], 5.5),
            (late, [5, 13, 30, 0], 14.0),
            (late, [4, 11, 30, 0], -12.0),
            (early, [3, 12, 30, 0], -12.0),
            (early, [3, 19, 30, 0], -5.0),
            (early, [4, 14, 30, 0], 14.0),
            // A Saturday, and the Sunday after.
            (late + 2 * 86_400, [0, 1, 30, 0], 2.0),
            (early + 3 * 86_400, [6, 22, 30, 0], -2.0),
        ] {
            assert_eq!(
                offset(seconds, wall),
                (hours * HOUR as f32) as i32,
                "{wall:?}"
            );
        }
    }

    #[test]
    fn the_time_is_that_of_the_system() {
        let since = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs_f64();
        let time = now();
        assert!((f64::from(time.seconds) + f64::from(time.fraction) - since).abs() < 1.0);
        assert!((0.0..1.0).contains(&time.fraction));
        assert!(time.offset.abs() <= 14 * 3600 && time.offset % 900 == 0);
        assert!((0..8).any(|_| random() != random()));
    }
}
