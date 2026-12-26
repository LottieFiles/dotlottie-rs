//! What an app and a script share: the inputs that the manifest lists for the script.
//!
//! The script has their values in a table in its mailbox, which code that the linker
//! wrote reads. What it sets is written there and on the tape, so that is what the player
//! goes by. Texts and lists stay here, and the table has how long they are.

use std::ffi::CStr;

use rustc_hash::FxHashMap;

use super::mailbox::{MAX_INPUTS, TABLE};
use crate::scene::{finite, Refused};

/// The most bytes of texts and lists a script's inputs may come to.
const MAX_HELD: usize = 1 << 24;
/// What one may keep of memory that it does not need, so that one that is short takes none
/// anew.
const SPARE: usize = 1 << 10;
const MOST: usize = MAX_INPUTS as usize;
/// Whether what has so many bytes of memory is to let go of them for `needed`. Else a script
/// could have each input keep as much as all of them may come to, which counts what is needed.
fn is_loose(has: usize, needed: usize) -> bool {
    has > (2 * needed).max(SPARE)
}

pub(crate) const OTHER_KIND: Refused = "an input there is not, or of another kind";

/// What an input is of, in the order `wit/script.wit` has them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub(crate) enum Kind {
    Number,
    Boolean,
    Color,
    Choice,
    Text,
    Trigger,
    Numbers,
}

impl Kind {
    /// What the id that a script has of an input of this kind is more than its number: so one
    /// is not taken for another, nor is a number that `find` did not give.
    pub(crate) const fn tag(self) -> u32 {
        (self as u32 + 1) * MAX_INPUTS
    }

    /// The number of the input that a script has this id of.
    fn number(self, id: u32) -> Result<u32, Refused> {
        let number = id ^ self.tag();

        (number < MAX_INPUTS).then_some(number).ok_or(OTHER_KIND)
    }
}

const _: () = assert!(MAX_INPUTS.is_power_of_two());

/// The value of an input of a script.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputValue<'a> {
    Number(f32),
    Boolean(bool),
    /// `0xRRGGBBAA`.
    Color(u32),
    /// The `value` of one of the options.
    Choice(u32),
    Text(&'a str),
    Numbers(&'a [f32]),
    /// How many times it is fired, or was.
    Trigger(u32),
}

impl InputValue<'_> {
    pub(crate) const fn kind(&self) -> Kind {
        match self {
            Self::Number(_) => Kind::Number,
            Self::Boolean(_) => Kind::Boolean,
            Self::Color(_) => Kind::Color,
            Self::Choice(_) => Kind::Choice,
            Self::Text(_) => Kind::Text,
            Self::Numbers(_) => Kind::Numbers,
            Self::Trigger(_) => Kind::Trigger,
        }
    }

    /// Whether a script can do anything with it: one that is not finite would stop it.
    pub(crate) fn is_valid(&self) -> bool {
        match self {
            Self::Number(number) => number.is_finite(),
            // All of them, as that is several times as fast as to stop at the first.
            Self::Numbers(numbers) => numbers.iter().fold(true, |is, of| is & of.is_finite()),
            _ => true,
        }
    }
}

/// An input that is of a text or a list has it here.
#[derive(Debug)]
enum Held {
    Nothing,
    Text(String),
    Numbers(Vec<f32>),
}

#[derive(Debug)]
struct Input {
    id: Box<CStr>,
    kind: Kind,
    is_readonly: bool,
    held: Held,
    /// Whether the script set it and the app has not asked since, or how often it fired.
    news: u32,
}

/// What the table has of an input: its value, or how long that is, and whether the app has
/// set it since the last `update`.
type Cell = [u32; 2];

/// From which input to which, or none.
#[derive(Clone, Copy, Debug)]
struct Span(usize, usize);

impl Span {
    const NONE: Self = Self(usize::MAX, 0);

    fn with(self, other: Self) -> Self {
        Self(self.0.min(other.0), self.1.max(other.1))
    }

    fn add(&mut self, id: usize) {
        *self = self.with(Self(id, id + 1));
    }
}

/// The inputs of one script. Its number for each is where that is in the list.
#[derive(Debug)]
pub(crate) struct Inputs {
    all: Vec<Input>,
    by_id: FxHashMap<Box<CStr>, u32>,
    cells: Vec<Cell>,
    /// What the script is to be told of, and what it was the last time.
    new: Span,
    told: Span,
    held: usize,
    /// How many have news for the app.
    news: u32,
    /// The first with a value that may have any, and the first trigger.
    next: [usize; 2],
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            by_id: FxHashMap::default(),
            cells: Vec::new(),
            new: Span::NONE,
            told: Span::NONE,
            held: 0,
            news: 0,
            next: [0; 2],
        }
    }
}

impl Inputs {
    /// Adds one that the manifest lists. Whether there was room, and none of that id.
    pub(crate) fn add(&mut self, id: &CStr, value: InputValue<'_>, is_readonly: bool) -> bool {
        if self.all.len() == MOST || self.by_id.contains_key(id) {
            return false;
        }
        let number = self.all.len() as u32;
        self.by_id.insert(id.into(), number);
        self.all.push(Input {
            id: id.into(),
            kind: value.kind(),
            is_readonly,
            held: Held::Nothing,
            news: 0,
        });
        self.cells.push([0; 2]);
        // It has what it starts with, or nothing if that is too long.
        let _ = self.put(number, value);

        true
    }

    /// The number of the one of that id.
    pub(crate) fn number(&self, id: &CStr) -> Option<u32> {
        self.by_id.get(id).copied()
    }

    /// What the script is to know it by, if it is of the kind it wants.
    pub(crate) fn find(&self, id: &[u8], kind: u32) -> Option<u32> {
        let id = std::ffi::CString::new(id).ok()?;
        let number = self.number(&id)?;
        let is = self.all[number as usize].kind;

        (is as u32 == kind).then_some(is.tag() | number)
    }

    pub(crate) fn is_readonly(&self, number: u32) -> bool {
        self.all
            .get(number as usize)
            .is_some_and(|input| input.is_readonly)
    }

    pub(crate) fn id(&self, number: u32) -> Option<&CStr> {
        self.all.get(number as usize).map(|input| &*input.id)
    }

    /// What it is now. A trigger has how often it fired since the app last asked.
    pub(crate) fn value(&self, number: u32) -> Option<InputValue<'_>> {
        let input = self.all.get(number as usize)?;
        let [bits, _] = self.cells[number as usize];

        Some(match (&input.held, input.kind) {
            (Held::Text(text), _) => InputValue::Text(text),
            (Held::Numbers(numbers), _) => InputValue::Numbers(numbers),
            (_, Kind::Number) => InputValue::Number(f32::from_bits(bits)),
            (_, Kind::Boolean) => InputValue::Boolean(bits != 0),
            (_, Kind::Color) => InputValue::Color(bits),
            (_, Kind::Choice) => InputValue::Choice(bits),
            (_, Kind::Trigger) => InputValue::Trigger(input.news),
            (_, Kind::Text) => InputValue::Text(""),
            (_, Kind::Numbers) => InputValue::Numbers(&[]),
        })
    }

    /// Has it be `value`, which is valid. Whether it was not already.
    fn put(&mut self, number: u32, value: InputValue<'_>) -> Result<bool, Refused> {
        let nth = number as usize;
        let input = self.all.get_mut(nth).ok_or(OTHER_KIND)?;
        if input.kind != value.kind() {
            return Err(OTHER_KIND);
        }
        let had = match &input.held {
            Held::Nothing => 0,
            Held::Text(text) => text.len(),
            Held::Numbers(numbers) => size_of_val(&numbers[..]),
        };
        let has = match value {
            InputValue::Text(text) => text.len(),
            InputValue::Numbers(numbers) => size_of_val(numbers),
            _ => 0,
        };
        if self.held - had + has > MAX_HELD {
            return Err("more than 16 MiB of texts and numbers");
        }

        let bits = match value {
            InputValue::Number(number) => number.to_bits(),
            InputValue::Boolean(is) => is.into(),
            InputValue::Color(bits) | InputValue::Choice(bits) => bits,
            // Those that the script has yet to hear of are not lost.
            InputValue::Trigger(_) => self.cells[nth][0],
            InputValue::Text(text) => {
                match &mut input.held {
                    Held::Text(held) if held == text => return Ok(false),
                    Held::Text(held) if is_loose(held.capacity(), has) => *held = text.to_owned(),
                    Held::Text(held) => {
                        held.clear();
                        held.push_str(text);
                    }
                    held => *held = Held::Text(text.to_owned()),
                }
                text.len() as u32
            }
            InputValue::Numbers(numbers) => {
                match &mut input.held {
                    Held::Numbers(held) if bytes_of(held) == bytes_of(numbers) => {
                        return Ok(false);
                    }
                    Held::Numbers(held) if is_loose(size_of::<f32>() * held.capacity(), has) => {
                        *held = numbers.to_vec();
                    }
                    Held::Numbers(held) => {
                        held.clear();
                        held.extend_from_slice(numbers);
                    }
                    held => *held = Held::Numbers(numbers.to_vec()),
                }
                numbers.len() as u32
            }
        };
        self.held = self.held - had + has;
        let is_list = matches!(input.kind, Kind::Text | Kind::Numbers);
        let is_new = is_list || self.cells[nth][0] != bits;
        self.cells[nth][0] = bits;

        Ok(is_new)
    }

    /// All the memory that texts and lists have, needed or not.
    #[cfg(test)]
    pub(crate) fn room(&self) -> usize {
        let room = self.all.iter().map(|input| match &input.held {
            Held::Nothing => 0,
            Held::Text(text) => text.capacity(),
            Held::Numbers(numbers) => size_of::<f32>() * numbers.capacity(),
        });
        room.sum()
    }

    /// From the app: a value that is valid. The script is told before its next `update`.
    pub(crate) fn set(&mut self, number: u32, value: InputValue<'_>) -> Result<(), Refused> {
        let is_new = self.put(number, value)?;
        let nth = number as usize;
        if let InputValue::Trigger(times) = value {
            self.cells[nth][0] = self.cells[nth][0].saturating_add(times);
            if times == 0 {
                return Ok(());
            }
        } else {
            // It is as the app has it, whatever the script made of it before.
            self.hear(nth, 0);
            if !is_new {
                return Ok(());
            }
        }
        self.cells[nth][1] = 1;
        self.new.add(nth);

        Ok(())
    }

    /// From the script, off the tape. The table has it already.
    pub(crate) fn set_by_script(&mut self, id: u32, value: InputValue<'_>) -> Result<(), Refused> {
        let number = value.kind().number(id)?;
        if let InputValue::Number(number) = value {
            finite([number])?;
        } else if !value.is_valid() {
            return Err("a number that is not finite");
        }
        if self.put(number, value)? {
            self.hear(number as usize, 1);
        }

        Ok(())
    }

    /// The same of a trigger.
    pub(crate) fn fire_by_script(&mut self, id: u32) -> Result<(), Refused> {
        let number = Kind::Trigger.number(id)?;
        let input = self.all.get(number as usize).ok_or(OTHER_KIND)?;
        if input.kind != Kind::Trigger {
            return Err(OTHER_KIND);
        }
        self.hear(number as usize, input.news.saturating_add(1));

        Ok(())
    }

    fn hear(&mut self, nth: usize, news: u32) {
        let had = std::mem::replace(&mut self.all[nth].news, news);
        self.news = self.news + u32::from(news > 0) - u32::from(had > 0);
        if news > 0 {
            let next = &mut self.next[usize::from(self.all[nth].kind == Kind::Trigger)];
            *next = nth.min(*next);
        }
    }

    /// The next input that the script has set or fired since this was last asked: first
    /// those with a value, so that a trigger is heard of when what goes with it is known.
    pub(crate) fn poll(&mut self) -> Option<(u32, u32)> {
        if self.news == 0 {
            return None;
        }
        // From where the last was found, so that to hear of all is to go through them once.
        let mut find = |is_trigger: bool| {
            let next = &mut self.next[usize::from(is_trigger)];
            let has_news =
                |input: &Input| input.news > 0 && (input.kind == Kind::Trigger) == is_trigger;
            let found = self.all[*next..].iter().position(has_news);
            *next = found.map_or(self.all.len(), |after| *next + after);

            found.map(|_| *next)
        };
        let nth = find(false).or_else(|| find(true))?;
        let news = self.all[nth].news;
        self.hear(nth, 0);

        Some((nth as u32, news))
    }

    /// Whether the script does not know all there is.
    pub(crate) fn is_due(&self) -> bool {
        self.new.1 > 0 || self.told.1 > 0
    }

    /// What the table starts with, for `init`. That the app fired something is news for the
    /// first `update`.
    pub(crate) fn start<R>(&mut self, post: impl FnOnce(u32, &[u32]) -> R) -> Option<R> {
        let mut cells = std::mem::take(&mut self.cells);
        let fired: Vec<_> = cells
            .iter_mut()
            .zip(&self.all)
            .map(|(cell, input)| {
                cell[1] = 0;
                match input.kind {
                    Kind::Trigger => std::mem::take(&mut cell[0]),
                    _ => 0,
                }
            })
            .collect();
        let posted = (!cells.is_empty()).then(|| post(TABLE, cells.as_flattened()));
        self.new = Span::NONE;
        for (nth, (cell, times)) in cells.iter_mut().zip(fired).enumerate() {
            if times > 0 {
                *cell = [times, 1];
                self.new.add(nth);
            }
        }
        self.cells = cells;

        posted
    }

    /// Has `post` put what is new in the table, and what no longer is.
    pub(crate) fn tell<R>(&mut self, post: impl FnOnce(u32, &[u32]) -> R) -> R {
        let Span(from, to) = self.new.with(self.told);
        let cells = &mut self.cells[from..to];
        let posted = post(TABLE + 8 * from as u32, cells.as_flattened());
        for (cell, input) in cells.iter_mut().zip(&self.all[from..to]) {
            cell[1] = 0;
            if input.kind == Kind::Trigger {
                cell[0] = 0;
            }
        }
        (self.told, self.new) = (self.new, Span::NONE);

        posted
    }

    /// The bytes of a text or a list, which has as many characters or numbers.
    pub(crate) fn bytes(&self, id: u32, kind: Kind, count: u32) -> Result<&[u8], Refused> {
        let number = kind.number(id)?;
        let input = self.all.get(number as usize);
        let input = input.filter(|input| input.kind == kind).ok_or(OTHER_KIND)?;
        let (bytes, has) = match &input.held {
            Held::Nothing => (&[][..], 0),
            Held::Text(text) => (text.as_bytes(), text.len()),
            Held::Numbers(numbers) => (bytes_of(numbers), numbers.len()),
        };
        // The script made room for as many as its table says.
        if has != count as usize {
            return Err("a table that was written over");
        }

        Ok(bytes)
    }
}

/// What an app set while no script ran, for the next one.
#[cfg(feature = "dotlottie")]
#[derive(Debug, Default)]
pub(crate) struct Kept(FxHashMap<Box<CStr>, Owned>);

#[cfg(feature = "dotlottie")]
#[derive(Debug)]
enum Owned {
    Plain(InputValue<'static>),
    Text(String),
    Numbers(Vec<f32>),
}

#[cfg(feature = "dotlottie")]
impl Kept {
    /// Keeps a value that is valid, in place of the last. All that is fired adds up.
    pub(crate) fn set(&mut self, id: &CStr, value: InputValue<'_>) {
        let had = self.0.get(id);
        let value = match value {
            InputValue::Number(number) => Owned::Plain(InputValue::Number(number)),
            InputValue::Boolean(is) => Owned::Plain(InputValue::Boolean(is)),
            InputValue::Color(color) => Owned::Plain(InputValue::Color(color)),
            InputValue::Choice(choice) => Owned::Plain(InputValue::Choice(choice)),
            InputValue::Text(text) => Owned::Text(text.to_owned()),
            InputValue::Numbers(numbers) => Owned::Numbers(numbers.to_vec()),
            InputValue::Trigger(times) => {
                let before = match had {
                    Some(Owned::Plain(InputValue::Trigger(before))) => *before,
                    _ => 0,
                };
                Owned::Plain(InputValue::Trigger(before.saturating_add(times)))
            }
        };
        self.0.insert(id.into(), value);
    }

    /// Sets those that there are, also the ones only a script sets: they may be what it
    /// had when it last ran.
    pub(crate) fn give(&self, inputs: &mut Inputs) {
        for (id, value) in &self.0 {
            let value = match value {
                Owned::Plain(value) => *value,
                Owned::Text(text) => InputValue::Text(text),
                Owned::Numbers(numbers) => InputValue::Numbers(numbers),
            };
            if let Some(number) = inputs.number(id) {
                // One of another kind is not meant for this script.
                let _ = inputs.set(number, value);
            }
        }
    }
}

fn bytes_of(numbers: &[f32]) -> &[u8] {
    // SAFETY: a number has no byte that is not set, and a byte can be anywhere.
    unsafe { std::slice::from_raw_parts(numbers.as_ptr().cast(), size_of_val(numbers)) }
}
