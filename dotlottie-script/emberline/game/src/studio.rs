//! Has the pictures and the sounds made while the game goes on. They are not in the file: what draws
//! them is far smaller than they are. Only what is seen first of all is in it, and that rough.
//!
//! Workers do it, each a part of a picture at a time, so a page needs no more than they do to have
//! it done on every core. First comes what is seen first, and rough: with pixels that are twice as
//! large each way it takes a quarter of the time. So the game begins soon, and what is as fine as it
//! gets comes after.

use std::collections::VecDeque;

use dotlottie_script::{message, Picture, Work, Worker};
use emberline_art::{
    parts::{self, Painter, BUSH, COUNT, CRATES, HOUSES, PROPS, ROWS, SKY, WORK},
    sound,
};
use emberline_core::level::{Hour, LEVELS};

use crate::view;

/// How many draw while nobody plays, while somebody does who sees rough pictures, and for an hour
/// that is not seen yet.
const MANY: usize = 8;
const SOME: usize = 4;
const FEW: usize = 2;
/// Each has the next to do when it is done, and need not wait for a frame.
const AHEAD: usize = 2;

/// How much larger the pixels of a picture are, first and at last.
const BY: [usize; 2] = [2, 1];
const FINE: usize = 1;
/// How much of the work the rough one takes.
const SHARE: [f32; 2] = [0.3, 1.0];

/// Those that are in the file, rough and of dusk: what the first level begins with.
const FILES: [(usize, &str); 5] = [(SKY, "sky"), (ROWS, "row-far"), (ROWS + 1, "row-middle"), (ROWS + 2, "row-near"), (HOUSES + 2, "house-terrace")];

const HOURS: [Hour; 3] = [Hour::Dusk, Hour::Night, Hour::Dawn];

message! {
    #[derive(Clone, Copy)]
    struct Ask {
        /// Which of `HOURS`.
        hour: u8,
        /// Which picture, or a sound: those are after them.
        what: u8,
        /// Which of `BY`.
        fine: u8,
        /// Which part of it, or which sound of its kind.
        nth: u8,
    }

    struct Made {
        pixels: Vec<u8>,
        samples: Vec<f32>,
    }
}

#[derive(Default)]
struct Maker(Painter);

impl Work for Maker {
    type Message = Ask;
    type Answer = Made;

    fn message(&mut self, Ask { hour, what, fine, nth }: Ask) -> Made {
        let (what, nth) = (usize::from(what), usize::from(nth));
        if what >= COUNT {
            return Made { pixels: Vec::new(), samples: sound::heard(what - COUNT, nth) };
        }

        Made { pixels: self.0.draw(HOURS[usize::from(hour)], what, BY[usize::from(fine)], nth), samples: Vec::new() }
    }
}

/// A picture that is being drawn.
struct Canvas {
    /// How many of its parts were asked for, a bit for each that came, and what they were.
    asked: usize,
    came: u32,
    pixels: Vec<u8>,
}

/// One of the pictures of an hour.
struct Sheet {
    /// By `BY`.
    canvases: [Canvas; 2],
    /// The finest that is there, and which of `BY` that is.
    there: Option<(usize, Picture)>,
}

impl Sheet {
    const BLANK: Self = Self { canvases: [const { Canvas { asked: 0, came: 0, pixels: Vec::new() } }; 2], there: None };

    fn is_there(&self, fine: usize) -> bool {
        self.there.as_ref().is_some_and(|(own, _)| *own >= fine)
    }

    /// How much there is to do yet until it is so fine, of 1.
    fn left(&self, what: usize, fine: usize) -> f32 {
        if self.is_there(fine) {
            return 0.0;
        }

        // It is not there before it is a picture.
        1.0 - self.canvases[fine].came.count_ones() as f32 / (parts::count(what, BY[fine]) as f32 + 0.5)
    }
}

type Set = [Sheet; COUNT];

/// One that works, and what it was asked for and has not answered.
struct One {
    worker: Worker<Maker>,
    waits: VecDeque<Ask>,
}

/// A sound that is there: which it is, and which of its kind.
pub struct Heard {
    pub what: usize,
    pub nth: usize,
    pub samples: Vec<f32>,
}

pub struct Studio {
    workers: Vec<One>,
    sets: [Set; 3],
    /// Which of the sets is wanted now.
    hour: usize,
    /// The pictures, by when they are seen: so many seconds after the start of the level.
    order: Vec<(usize, f32)>,
    sounds: VecDeque<Ask>,
    /// How much was drawn of what was waited for, by `WORK`, and in how many seconds.
    drawn: f32,
    spent: f32,
}

impl Studio {
    pub fn new() -> Self {
        let kinds = sound::ALL.iter().enumerate();
        let sounds = kinds.flat_map(|(what, &(_, count, _))| (0..count).map(move |nth| Ask { hour: 0, what: (COUNT + what) as u8, fine: 0, nth: nth as u8 })).collect();

        Self { workers: Vec::new(), sets: [const { [Sheet::BLANK; COUNT] }; 3], hour: 0, order: Vec::new(), sounds, drawn: 0.0, spent: 0.0 }
    }

    /// Has the pictures for a level be made next.
    pub fn want(&mut self, level: usize) {
        self.hour = LEVELS[level].hour as usize;
        let next = (self.hour + 1) % HOURS.len();
        for (hour, set) in self.sets.iter_mut().enumerate() {
            // Two hours are as much as a phone may have room for.
            if hour != self.hour && hour != next {
                *set = [Sheet::BLANK; COUNT];
            }
        }
        if self.hour == 0 {
            for (what, name) in FILES {
                let sheet = &mut self.sets[0][what];
                if sheet.there.is_none() {
                    let picture = Picture::new();
                    sheet.there = picture.load(&format!("{name}.webp")).then_some((0, picture));
                }
            }
        }
        // What is seen from the first moment, and soon after.
        let mut order = vec![(SKY, 0.0), (ROWS, 0.0), (ROWS + 1, 0.0), (ROWS + 2, 0.0), (BUSH, 1.0)];
        let own = &LEVELS[level];
        let mut left = 0.0;
        for (nth, piece) in own.pieces.iter().enumerate() {
            left += if nth > 0 { piece.gap } else { 0.0 };
            // It comes into view so far ahead.
            let when = |x: f32| ((x - 18.0) / own.fast).max(0.0);
            order.push((HOUSES + piece.house as usize, when(left)));
            for &(x, thing) in piece.things {
                order.extend(view::prop(thing).map(|nth| (PROPS + nth, when(left + x))));
            }
            left += piece.house.width();
        }
        order.extend((CRATES..PROPS).map(|what| (what, 3.0)));
        // Those that only other levels have.
        order.extend((0..COUNT).map(|what| (what, f32::MAX)));
        order.sort_by(|one, other| one.1.total_cmp(&other.1));
        self.order.clear();
        for (what, when) in order {
            if self.order.iter().all(|&(other, _)| other != what) {
                self.order.push((what, when));
            }
        }
    }

    /// What comes next, if there is anything to do.
    fn next(&mut self, is_waited_for: bool) -> Option<Ask> {
        // The short ones first. What goes on all the time can begin a little later.
        if let Some(sound) = self.sounds.pop_front_if(|sound| usize::from(sound.what) < COUNT + sound::WIND) {
            return Some(sound);
        }
        // Of the next hour none is rough: it is done before it is seen.
        let next = (self.hour + 1) % HOURS.len();
        for (hour, fine) in [(self.hour, 0), (self.hour, FINE), (next, FINE)].into_iter().take(if is_waited_for { 2 } else { 3 }) {
            if let Some(sound) = self.sounds.pop_front_if(|_| fine == FINE) {
                return Some(sound);
            }
            for &(what, _) in &self.order {
                let sheet = &mut self.sets[hour][what];
                let is_done = sheet.is_there(fine) || sheet.canvases[FINE].asked == parts::count(what, BY[FINE]);
                let canvas = &mut sheet.canvases[fine];
                if !is_done && canvas.asked < parts::count(what, BY[fine]) {
                    canvas.asked += 1;
                    return Some(Ask { hour: hour as u8, what: what as u8, fine: fine as u8, nth: canvas.asked as u8 - 1 });
                }
            }
        }

        None
    }

    /// Takes what was made, and asks for more. `is_still` is while a frame may take longer.
    pub fn step(&mut self, delta: f32, is_still: bool) -> Vec<Heard> {
        let mut sounds = Vec::new();
        let is_waited_for = !self.is_all_there();
        if is_waited_for {
            self.spent += delta;
        }
        for nth in 0..self.workers.len() {
            while let Some(made) = self.workers[nth].worker.poll() {
                let Some(ask) = self.workers[nth].waits.pop_front() else { break };
                let what = usize::from(ask.what);
                if what >= COUNT {
                    sounds.push(Heard { what: what - COUNT, nth: usize::from(ask.nth), samples: made.samples });
                } else {
                    self.put(ask, &made.pixels);
                }
            }
        }
        // While somebody plays the game has the cores first.
        let count = match (is_waited_for, is_still) {
            (true, true) => MANY,
            (true, false) => SOME,
            (false, _) => FEW,
        };
        'asked: for ahead in 1..=AHEAD {
            for nth in 0..count {
                if self.workers.get(nth).is_some_and(|one| one.waits.len() >= ahead) {
                    continue;
                }
                let Some(ask) = self.next(is_waited_for) else { break 'asked };
                if nth == self.workers.len() {
                    self.workers.push(One { worker: Worker::new(), waits: VecDeque::new() });
                }
                self.workers[nth].worker.post(&ask);
                self.workers[nth].waits.push_back(ask);
            }
        }
        // Those that have nothing to do give back their memory.
        self.workers.retain(|one| !one.waits.is_empty());
        self.show(is_still);

        sounds
    }

    fn put(&mut self, ask: Ask, part: &[u8]) {
        let (what, fine, nth) = (usize::from(ask.what), usize::from(ask.fine), usize::from(ask.nth));
        let sheet = &mut self.sets[usize::from(ask.hour)][what];
        // It may be of an hour that is not wanted any more, or rough and too late.
        if sheet.is_there(fine) || sheet.canvases[fine].asked <= nth {
            return;
        }
        let canvas = &mut sheet.canvases[fine];
        let [wide, high] = parts::size(what, BY[fine]);
        canvas.pixels.resize(wide * high * 4, 0);
        let at = nth * parts::HIGH * wide * 4;
        canvas.pixels[at..at + part.len()].copy_from_slice(part);
        canvas.came |= 1 << nth;
        if usize::from(ask.hour) == self.hour {
            self.drawn += WORK[what] * SHARE[fine] / parts::count(what, BY[fine]) as f32;
        }
    }

    /// Makes one that is done a picture. That is a long way for so many pixels.
    fn show(&mut self, is_still: bool) {
        let next = (self.hour + 1) % HOURS.len();
        // What comes later can wait until nobody plays.
        for hour in [self.hour, next].into_iter().take(if is_still { 2 } else { 1 }) {
            for (what, sheet) in self.sets[hour].iter_mut().enumerate() {
                for fine in [FINE, 0] {
                    if sheet.is_there(fine) || sheet.canvases[fine].came.count_ones() as usize != parts::count(what, BY[fine]) {
                        continue;
                    }
                    let [wide, high] = parts::size(what, BY[fine]);
                    let picture = Picture::new();
                    picture.set_pixels(wide as u32, high as u32, &sheet.canvases[fine].pixels);
                    sheet.there = Some((fine, picture));
                    sheet.canvases[..=fine].iter_mut().for_each(|canvas| canvas.pixels = Vec::new());
                    return;
                }
            }
        }
    }

    fn is_all_there(&self) -> bool {
        self.sets[self.hour].iter().all(|sheet| sheet.is_there(FINE))
    }

    /// Whether there is not yet what is seen so many seconds after the start.
    pub fn lacks(&self, at: f32) -> bool {
        self.order.iter().take_while(|(_, when)| *when <= at).any(|&(what, _)| !self.sets[self.hour][what].is_there(0))
    }

    /// Whether all will be there, if rough, when it is seen by who goes on from there: 1, or else
    /// how much of the time until then is over. This device draws as fast as it did so far.
    pub fn ready(&self, at: f32) -> f32 {
        if self.drawn == 0.0 {
            return if self.lacks(f32::MAX) { 0.0 } else { 1.0 };
        }
        let (mut work, mut wait) = (0.0, 0.0_f32);
        for &(what, when) in self.order.iter().filter(|(_, when)| *when < f32::MAX) {
            work += WORK[what] * SHARE[0] * self.sets[self.hour][what].left(what, 0);
            // Some more, as not every part takes as long. What is seen by then is to be there.
            let takes = if work > 0.0 { work * 1.3 * self.spent / self.drawn + 0.1 } else { 0.0 };
            wait = wait.max(takes - (when - at).max(0.0));
        }
        if wait <= 0.0 && !self.lacks(at + 0.2) {
            return 1.0;
        }

        (self.spent / (self.spent + wait.max(0.05))).min(0.99)
    }

    /// One of those that are wanted, and how fine it is, once it is there.
    pub fn picture(&self, what: usize) -> Option<&(usize, Picture)> {
        self.sets[self.hour][what].there.as_ref()
    }
}
