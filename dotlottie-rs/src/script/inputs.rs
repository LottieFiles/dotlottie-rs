use std::ffi::CStr;

use rustc_hash::FxHashMap;

use super::mailbox::{MAX_INPUTS, TABLE};
use crate::scene::{finite, Refused};

const MAX_HELD: usize = 1 << 24;
const SPARE: usize = 1 << 10;
const MOST: usize = MAX_INPUTS as usize;
fn is_loose(has: usize, needed: usize) -> bool {
    has > (2 * needed).max(SPARE)
}

pub(crate) const OTHER_KIND: Refused = "an input there is not, or of another kind";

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
    pub(crate) const fn tag(self) -> u32 {
        (self as u32 + 1) * MAX_INPUTS
    }

    fn number(self, id: u32) -> Result<u32, Refused> {
        let number = id ^ self.tag();

        (number < MAX_INPUTS).then_some(number).ok_or(OTHER_KIND)
    }
}

const _: () = assert!(MAX_INPUTS.is_power_of_two());

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputValue<'a> {
    Number(f32),
    Boolean(bool),
    Color(u32),
    Choice(u32),
    Text(&'a str),
    Numbers(&'a [f32]),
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

    pub(crate) fn is_valid(&self) -> bool {
        match self {
            Self::Number(number) => number.is_finite(),
            Self::Numbers(numbers) => numbers.iter().fold(true, |is, of| is & of.is_finite()),
            _ => true,
        }
    }
}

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
    news: u32,
}

type Cell = [u32; 2];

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

#[derive(Debug)]
pub(crate) struct Inputs {
    all: Vec<Input>,
    by_id: FxHashMap<Box<CStr>, u32>,
    cells: Vec<Cell>,
    new: Span,
    told: Span,
    held: usize,
    news: u32,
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
        let _ = self.put(number, value);

        true
    }

    pub(crate) fn number(&self, id: &CStr) -> Option<u32> {
        self.by_id.get(id).copied()
    }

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

    #[cfg(test)]
    pub(crate) fn room(&self) -> usize {
        let room = self.all.iter().map(|input| match &input.held {
            Held::Nothing => 0,
            Held::Text(text) => text.capacity(),
            Held::Numbers(numbers) => size_of::<f32>() * numbers.capacity(),
        });
        room.sum()
    }

    pub(crate) fn set(&mut self, number: u32, value: InputValue<'_>) -> Result<(), Refused> {
        let is_new = self.put(number, value)?;
        let nth = number as usize;
        if let InputValue::Trigger(times) = value {
            self.cells[nth][0] = self.cells[nth][0].saturating_add(times);
            if times == 0 {
                return Ok(());
            }
        } else {
            self.hear(nth, 0);
            if !is_new {
                return Ok(());
            }
        }
        self.cells[nth][1] = 1;
        self.new.add(nth);

        Ok(())
    }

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

    pub(crate) fn poll(&mut self) -> Option<(u32, u32)> {
        if self.news == 0 {
            return None;
        }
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

    pub(crate) fn is_due(&self) -> bool {
        self.new.1 > 0 || self.told.1 > 0
    }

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

    pub(crate) fn bytes(&self, id: u32, kind: Kind, count: u32) -> Result<&[u8], Refused> {
        let number = kind.number(id)?;
        let input = self.all.get(number as usize);
        let input = input.filter(|input| input.kind == kind).ok_or(OTHER_KIND)?;
        let (bytes, has) = match &input.held {
            Held::Nothing => (&[][..], 0),
            Held::Text(text) => (text.as_bytes(), text.len()),
            Held::Numbers(numbers) => (bytes_of(numbers), numbers.len()),
        };
        if has != count as usize {
            return Err("a table that was written over");
        }

        Ok(bytes)
    }
}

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

    pub(crate) fn give(&self, inputs: &mut Inputs) {
        for (id, value) in &self.0 {
            let value = match value {
                Owned::Plain(value) => *value,
                Owned::Text(text) => InputValue::Text(text),
                Owned::Numbers(numbers) => InputValue::Numbers(numbers),
            };
            if let Some(number) = inputs.number(id) {
                let _ = inputs.set(number, value);
            }
        }
    }
}

fn bytes_of(numbers: &[f32]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(numbers.as_ptr().cast(), size_of_val(numbers)) }
}
