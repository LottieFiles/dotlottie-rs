//! What the designer of an animation left open: its slots, which a script fills, and the
//! moments that have a name.
//!
//! ThorVG makes all of an animation anew for a slot, so it is told once a frame, however
//! often the script set any: see [`Scene::set_frames`]. It has each slot by itself, as it
//! reads what it is told, an image too, whenever that is told again.

use std::collections::btree_map::{BTreeMap, Entry};
use std::ffi::{c_char, c_ulong, CStr};

use super::{channels, sizes, tvg};
use super::{Refused, Scene, TOO_MUCH};
use crate::json::{write_f32, write_seq, write_str, ObjWriter, Value};
use crate::renderer::slots::{slot_to_json_string, text_slot_from_json, SlotType, TextSlot};

/// What a byte of an animation takes to be looked through, as steps.
const BYTE_WORK: usize = 16;
/// And one of a text to be laid out.
const TEXT_WORK: usize = 64;
const MAX_TEXT: usize = 1 << 16;
/// How long the id of a slot may be, as a script cannot ask for a longer one.
const MAX_NAME: usize = 1 << 10;
/// The bits of a slot's id that say which it is of its animation. Those above say which
/// animation that is.
const NTH_BITS: u32 = 16;
/// What the name of an image has before it, for ThorVG to ask for that and not for a file
/// next to the animation.
const MARK: char = '\u{1}';
const ANOTHER_KIND: Refused = "a slot of another kind";

/// What an animation has open.
#[derive(Default)]
pub(super) struct Open {
    slots: Vec<(Box<str>, Fill)>,
    /// From which frame to which each is.
    markers: Vec<(Box<str>, [f32; 2])>,
}

/// What a slot is filled with.
enum Fill {
    Color,
    /// All that the designer set of it, and how long that is when it is written down.
    Text(TextSlot, usize),
    /// How large the image is that is there.
    Image([f32; 2]),
    Number,
    Point,
}

impl Fill {
    /// Its number in the contract.
    const fn kind(&self) -> u32 {
        match self {
            Self::Color => 0,
            Self::Text(..) => 1,
            Self::Image(_) => 2,
            Self::Number => 3,
            Self::Point => 4,
        }
    }

    /// What a property that is a `ty` is filled with, if it starts as `start`.
    fn of(ty: Type, start: &Value) -> Option<Self> {
        match ty {
            Type::Image => {
                let sides = ["w", "h"].map(|side| start.f32_field(side).unwrap_or_default());
                (sides != [0.0; 2]).then_some(Self::Image(sides))
            }
            Type::Text => {
                // ThorVG looks for the font that each names.
                let text = text_slot_from_json(start)?;
                let mut texts = text.keyframes.iter().map(|frame| &frame.text_document);
                if !texts.all(|text| text.font_name.is_some()) {
                    return None;
                }
                let len = slot_to_json_string(&SlotType::Text(text.clone())).len();
                Some(Self::Text(text, len))
            }
            // A place that is one number for each side has none of its own.
            _ if start.get("k").is_none() => None,
            Type::Color => Some(Self::Color),
            Type::Float | Type::Opacity => Some(Self::Number),
            Type::Scalar | Type::Vector => Some(Self::Point),
        }
    }
}

/// What ThorVG has a property as. All that have the same id it fills with what the first of
/// them is, so they have to be the same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Type {
    Color,
    Text,
    Image,
    Float,
    Opacity,
    /// A size, a scale, or what something turns about.
    Scalar,
    /// A place, which may move along a curve.
    Vector,
}

/// What an object in an animation is, by where it is. It is how ThorVG goes through one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Asset,
    Layer,
    Transform,
    /// Which is one of many, by its `ty`.
    Shape,
    /// How the copies of a repeater are moved.
    Copies,
    Text,
    Align,
    /// Some letters of a text: which they are, and how they look.
    Range,
    Selector,
    Style,
    /// What ThorVG does not know, or has no slots in that can be filled. For some of those that
    /// it does find there it does not know whose they are, and of others it has no way to read
    /// what they are to be: either ends the process.
    Other,
}

impl Place {
    /// What is at `key` of what is here.
    fn at(self, ty: &str, key: &str) -> Self {
        match (self, ty, key) {
            (Self::Asset, _, "layers") => Self::Layer,
            (Self::Layer, _, "ks") => Self::Transform,
            (Self::Layer, _, "shapes") | (Self::Shape, "gr", "it") => Self::Shape,
            (Self::Layer, _, "t") => Self::Text,
            (Self::Shape, "rp", "tr") => Self::Copies,
            (Self::Text, _, "a") => Self::Range,
            (Self::Text, _, "m") => Self::Align,
            (Self::Range, _, "s") => Self::Selector,
            (Self::Range, _, "a") => Self::Style,
            _ => Self::Other,
        }
    }

    /// What the property at `key` of what is here is, if it can be filled.
    fn property(self, ty: &str, key: &str) -> Option<Type> {
        let at = match self {
            // One of a group is as that of a layer.
            Self::Shape if ty == "tr" => Self::Transform,
            _ => self,
        };

        Some(match (at, ty, key) {
            (Self::Layer, _, "tm") => Type::Float,
            (Self::Transform | Self::Copies, _, "a" | "s") => Type::Scalar,
            (Self::Transform | Self::Copies, _, "p") => Type::Vector,
            (Self::Transform | Self::Copies, _, "r") => Type::Float,
            (Self::Transform, _, "sa" | "sk") => Type::Float,
            (Self::Transform, _, "o") | (Self::Copies, _, "eo" | "so") => Type::Opacity,
            (Self::Shape, "rc" | "el", "s") => Type::Scalar,
            (Self::Shape, "rc" | "el" | "sr", "p") => Type::Vector,
            (Self::Shape, "rc" | "sr" | "rd", "r") => Type::Float,
            (Self::Shape, "sr", "ir" | "is" | "or" | "os" | "pt") => Type::Float,
            (Self::Shape, "fl" | "st", "c") => Type::Color,
            (Self::Shape, "fl" | "st" | "gf" | "gs", "o") => Type::Opacity,
            (Self::Shape, "st" | "gs", "w") => Type::Float,
            (Self::Shape, "gf" | "gs", "e" | "s") => Type::Scalar,
            (Self::Shape, "gf" | "gs", "a" | "h") => Type::Float,
            (Self::Shape, "tm", "e" | "o" | "s") => Type::Float,
            (Self::Shape, "rp", "c" | "o") => Type::Float,
            (Self::Shape, "op", "a" | "ml") => Type::Float,
            (Self::Shape, "pb", "a") | (Self::Shape, "zz", "s") => Type::Float,
            (Self::Text, _, "d") => Type::Text,
            (Self::Align, _, "a") => Type::Scalar,
            (Self::Selector, _, "a" | "e" | "ne" | "o" | "s" | "sm" | "xe") => Type::Float,
            (Self::Style, _, "fc" | "sc") => Type::Color,
            (Self::Style, _, "fo" | "o" | "so") => Type::Opacity,
            (Self::Style, _, "ls" | "r" | "sw" | "t") => Type::Float,
            (Self::Style, _, "p") => Type::Vector,
            (Self::Style, _, "s") => Type::Scalar,
            _ => return None,
        })
    }
}

/// A property that says that it is a slot.
struct Found<'v> {
    id: &'v str,
    /// Which object of ThorVG's it is of.
    owner: u32,
    /// What it is and is made of. `None` if it cannot be filled.
    what: Option<(Type, &'v Value<'v>)>,
}

/// Looks through an animation for all that is a slot, also where none can be filled: an id that
/// is there too is not to be filled anywhere.
#[derive(Default)]
struct Search<'v> {
    found: Vec<Found<'v>>,
    owners: u32,
}

/// Whether ThorVG, which does not tell strings from what is around them, could stumble on one.
fn is_confusing(text: &str) -> bool {
    text.contains(['{', '}', '"'])
}

/// Whether ThorVG lets go of a shape as it reads it, or of what a layer draws. The slots of
/// those it keeps, and writes to what is there by then.
fn is_let_go(value: &Value) -> bool {
    let is_not = |key, usual| value.get(key).is_some_and(|is| *is != Value::Bool(usual));

    is_not("hd", false) || is_not("fillEnabled", true)
}

impl<'v> Search<'v> {
    /// Looks in what is at a `place`. If it is a property it is a `ty`. Whether any string in
    /// it [is confusing](is_confusing).
    fn look(&mut self, value: &'v Value<'v>, place: Place, ty: Option<Type>, owner: u32) -> bool {
        let fields = match value {
            Value::Array(items) => {
                let mut is_unsure = false;
                for item in items {
                    is_unsure |= self.look(item, place, None, owner);
                }
                return is_unsure;
            }
            Value::Object(fields) => fields,
            // It gives up on a shape where it finds this and no value after it.
            Value::String(text) => return is_confusing(text) || text == "ty",
            _ => return false,
        };
        let is_part = matches!(
            place,
            Place::Copies | Place::Align | Place::Selector | Place::Style | Place::Other
        );
        let owner = if is_part {
            owner
        } else {
            self.owners += 1;
            self.owners
        };
        let first = self.found.len();
        if let Some(id) = value.str_field("sid") {
            let is_image = place == Place::Asset
                && value.str_field("p").is_some()
                && value.get("layers").is_none();
            let ty = if is_image { Some(Type::Image) } else { ty };
            let what = ty.map(|ty| (ty, value));
            self.found.push(Found { id, owner, what });
        }

        let kind = value.str_field("ty").unwrap_or_default();
        let is_gone = matches!(place, Place::Shape | Place::Layer) && is_let_go(value);
        let mut is_unsure = false;
        for (key, field) in fields {
            // Those of an effect are not known to ThorVG.
            if place == Place::Layer && key == "ef" {
                continue;
            }
            let (at, ty) = (place.at(kind, key), place.property(kind, key));
            let inner = self.found.len();
            is_unsure |= is_confusing(key);
            is_unsure |= self.look(field, at, ty, owner);
            // A layer that is hidden still moves those that are fixed to it.
            if is_gone && matches!(at, Place::Shape | Place::Text) {
                self.close(inner);
            }
        }
        // It looks for what a shape is that does not start by saying so, and may take it for
        // another.
        let is_late = fields.first().is_none_or(|(key, _)| key != "ty");
        if place == Place::Shape && (is_gone || is_unsure && is_late) {
            self.close(first);
        }

        is_unsure
    }

    /// Has none of those that were found since be filled.
    fn close(&mut self, since: usize) {
        for found in &mut self.found[since..] {
            found.what = None;
        }
    }

    /// Those that can be filled, in the order of their ids. `starts` are what those are that
    /// say so in one place for all of the animation.
    fn slots(self, starts: &BTreeMap<&str, &Value>) -> Vec<(Box<str>, Fill)> {
        let mut ids: BTreeMap<c_ulong, Found<'v>> = BTreeMap::new();
        for found in self.found {
            match ids.entry(hash_of(found.id)) {
                Entry::Vacant(slot) => {
                    slot.insert(found);
                }
                Entry::Occupied(mut slot) => {
                    let first = slot.get_mut();
                    let ty = |found: &Found| found.what.map(|(ty, _)| ty);
                    // Of two that are of one object it fills the first only.
                    let is_same = first.id == found.id && first.owner != found.owner;
                    if !is_same || ty(first) != ty(&found) {
                        first.what = None;
                    }
                    first.owner = found.owner;
                }
            }
        }
        let mut slots: Vec<_> = ids
            .into_values()
            .filter(|found| found.id.len() <= MAX_NAME)
            .filter_map(|found| {
                let (ty, value) = found.what?;
                let start = starts.get(found.id).and_then(|start| start.get("p"));
                Some((found.id.into(), Fill::of(ty, start.unwrap_or(value))?))
            })
            .collect();
        slots.sort_unstable_by(|(a, _): &(Box<str>, _), (b, _)| a.cmp(b));
        slots.truncate(1 << NTH_BITS);

        slots
    }
}

/// The number that ThorVG knows an id by: `djb2Encode`. It ends at a zero, and two ids can have
/// the same.
fn hash_of(id: &str) -> c_ulong {
    let bytes = id.bytes().take_while(|&byte| byte != 0);
    bytes.fold(5381, |hash: c_ulong, byte| {
        hash.wrapping_mul(33)
            .wrapping_add(byte as c_char as c_ulong)
    })
}

impl Open {
    fn read(data: &[u8]) -> Self {
        let json = std::str::from_utf8(data).ok();
        let Some(json) = json.and_then(|json| Value::parse_strict(json).ok()) else {
            return Self::default();
        };
        let mut search = Search::default();
        for (key, field) in json.as_object().unwrap_or_default() {
            let place = match &**key {
                "assets" => Place::Asset,
                "layers" => Place::Layer,
                // Also in what slots start as, where ThorVG finds more of them.
                _ => Place::Other,
            };
            search.look(field, place, None, 0);
        }
        let starts = json.get("slots").and_then(Value::as_object);
        let starts = starts.into_iter().flatten();
        let starts = starts.map(|(id, start)| (&**id, start)).collect();

        // Where they are is told from where the time of the animation starts, and not from
        // the first frame it shows.
        let first = json.f32_field("ip").unwrap_or_default();
        let markers = json.get("markers").and_then(Value::as_array);
        let markers = markers.into_iter().flatten().filter_map(|marker| {
            let begin = marker.f32_field("tm")? - first;
            let end = begin + marker.f32_field("dr").unwrap_or_default();
            let is_somewhere = begin.is_finite() && end.is_finite();
            is_somewhere.then_some((marker.str_field("cm")?.into(), [begin, end]))
        });

        Self {
            slots: search.slots(&starts),
            markers: markers.collect(),
        }
    }
}

/// What the script filled of the slots of one node.
#[derive(Clone, Default)]
pub(super) struct Filled {
    /// By which slot of the animation it is.
    slots: BTreeMap<u16, Told>,
    pub(super) is_stale: bool,
}

/// What a slot is filled with, as ThorVG is told it.
#[derive(Clone, Default)]
struct Told {
    /// With a zero at its end, or empty for what the designer made it.
    json: Vec<u8>,
    /// What ThorVG has it as, or 0.
    code: u32,
    /// What it takes ThorVG to read it, as steps.
    work: usize,
    is_stale: bool,
}

impl Filled {
    /// The same for an animation that was read anew.
    pub(super) fn anew(&self) -> Self {
        let mut copy = self.clone();
        for told in copy.slots.values_mut() {
            (told.code, told.is_stale) = (0, true);
        }
        copy.is_stale = !copy.slots.is_empty();

        copy
    }

    /// What it takes to fill all of them once more, as steps.
    pub(super) fn work(&self) -> usize {
        let work = self.slots.values().map(|told| {
            let read = BYTE_WORK * told.json.len();
            told.work.saturating_add(read)
        });
        work.fold(0, usize::saturating_add)
    }

    /// Has ThorVG have the slots as they are here.
    ///
    /// # Safety
    /// `animation` is alive, and the one that this was used with before.
    pub(super) unsafe fn flush(&mut self, animation: tvg::Tvg_Animation) {
        self.is_stale = false;
        // SAFETY: the caller's.
        unsafe {
            // It may be making the animation on a thread of its own, and to fill a slot does
            // not wait for that. This does, and changes nothing.
            let volume = tvg::tvg_lottie_animation_get_volume(animation);
            tvg::tvg_lottie_animation_set_volume(animation, volume);
        }
        for told in self.slots.values_mut().filter(|told| told.is_stale) {
            told.is_stale = false;
            // SAFETY: as above, and it copies what it is told.
            unsafe {
                if told.code != 0 {
                    tvg::tvg_lottie_animation_del_slot(animation, told.code);
                    told.code = 0;
                }
                if let Ok(json) = CStr::from_bytes_with_nul(&told.json) {
                    told.code = tvg::tvg_lottie_animation_gen_slot(animation, json.as_ptr());
                }
                // With 0 it would have all of them as the designer made them.
                if told.code != 0 {
                    tvg::tvg_lottie_animation_apply_slot(animation, told.code);
                }
            }
        }
    }
}

/// The name of an image that ThorVG asks for, if it is one that a slot is filled with.
pub(super) fn name_of(asked: &str) -> &str {
    asked.split_once(MARK).map_or(asked, |(_, name)| name)
}

impl Scene {
    /// Which of [`Scene::lotties`] a node shows, and what that has open. `None` if it shows
    /// none.
    fn open(&mut self, id: u32) -> Result<Option<(u16, &Open)>, Refused> {
        let sprite = self.sprite(id)?;
        if sprite.is_empty() {
            return Ok(None);
        }
        let index = sprite.lottie;
        let nth = usize::from(index);
        if self.lotties[nth].open.is_none() {
            self.spend(BYTE_WORK * self.lotties[nth].data.len())?;
            let open = Open::read(&self.lotties[nth].data);
            self.lotties[nth].open = Some(open);
        }

        Ok(self.lotties[nth].open.as_ref().map(|open| (index, open)))
    }

    /// The id of a slot, if the animation has it and it is of that kind.
    pub(crate) fn find_slot(
        &mut self,
        id: u32,
        name: &[u8],
        kind: u32,
    ) -> Result<Option<u32>, Refused> {
        let Some((index, open)) = self.open(id)? else {
            return Ok(None);
        };
        // They are in the order of their ids.
        let found = open
            .slots
            .binary_search_by(|(id, _)| id.as_bytes().cmp(name));
        let found = found.ok().filter(|&nth| open.slots[nth].1.kind() == kind);

        Ok(found.map(|nth| u32::from(index) << NTH_BITS | nth as u32))
    }

    /// The frames of a marker, among those that there are.
    pub(crate) fn marker(&mut self, id: u32, name: &[u8]) -> Result<Option<[f32; 2]>, Refused> {
        let Some((_, open)) = self.open(id)? else {
            return Ok(None);
        };
        let mut markers = open.markers.iter();
        let found = markers.find(|(marker, _)| marker.as_bytes() == name);
        let found = found.map(|(_, ends)| *ends);
        let last = self.sprite(id)?.info.frames;

        Ok(found.map(|ends| ends.map(|frame| frame.clamp(0.0, last))))
    }

    /// What a slot is filled with now, and what it is.
    fn slot_of(&mut self, id: u32, slot: u32) -> Result<(u16, &str, &Fill), Refused> {
        let open = self.open(id)?;
        let open = open.filter(|(index, _)| u32::from(*index) == slot >> NTH_BITS);
        let nth = slot as u16;
        let found = open.and_then(|(_, open)| open.slots.get(usize::from(nth)));
        let (name, fill) = found.ok_or("a slot of another animation")?;

        Ok((nth, name, fill))
    }

    /// Fills a slot with what `write` makes of what it is, if that is of the kind to be. That
    /// takes ThorVG so much `work` to read. Whether it was filled with something else.
    fn fill_slot(
        &mut self,
        id: u32,
        slot: u32,
        work: usize,
        write: impl FnOnce(&Fill, &mut String) -> bool,
    ) -> Result<bool, Refused> {
        let (nth, name, fill) = self.slot_of(id, slot)?;
        let mut json = String::new();
        let mut slots = ObjWriter::new(&mut json);
        let mut property = ObjWriter::new(slots.field(name));
        let is_it = write(fill, property.field("p"));
        property.finish();
        slots.finish();
        if !is_it {
            return Err(ANOTHER_KIND);
        }
        json.push('\0');

        self.tell_slot(id, nth, json.into_bytes(), work)
    }

    fn tell_slot(
        &mut self,
        id: u32,
        nth: u16,
        json: Vec<u8>,
        work: usize,
    ) -> Result<bool, Refused> {
        let filled = self.sprite(id)?.filled.get_or_insert_default();
        let told = filled.slots.entry(nth).or_default();
        let is_other = told.json != json;
        if is_other {
            (told.json, told.work, told.is_stale) = (json, work, true);
            filled.is_stale = true;
        }

        Ok(is_other)
    }

    pub(crate) fn set_slot_color(&mut self, id: u32, slot: u32, to: u32) -> Result<(), Refused> {
        let [r, g, b, _] = channels(to).map(|channel| f32::from(channel) / 255.0);
        self.fill_slot(id, slot, 0, |fill, out| {
            write_value(out, |out| {
                write_seq(out, &[r, g, b], |of, out| write_f32(*of, out))
            });
            matches!(fill, Fill::Color)
        })?;

        Ok(())
    }

    pub(crate) fn set_slot_number(&mut self, id: u32, slot: u32, to: f32) -> Result<(), Refused> {
        let [to] = sizes([to])?;
        self.fill_slot(id, slot, 0, |fill, out| {
            write_value(out, |out| write_f32(to, out));
            matches!(fill, Fill::Number)
        })?;

        Ok(())
    }

    pub(crate) fn set_slot_point(
        &mut self,
        id: u32,
        slot: u32,
        to: [f32; 2],
    ) -> Result<(), Refused> {
        let to = sizes(to)?;
        self.fill_slot(id, slot, 0, |fill, out| {
            write_value(out, |out| {
                write_seq(out, &to, |of, out| write_f32(*of, out))
            });
            matches!(fill, Fill::Point)
        })?;

        Ok(())
    }

    /// Has a text say something else, and be as the designer made it but for that.
    pub(crate) fn set_slot_text(&mut self, id: u32, slot: u32, to: &[u8]) -> Result<(), Refused> {
        if to.len() > MAX_TEXT {
            return Err("a text longer than 65,536 bytes");
        }
        let to = std::str::from_utf8(to).map_err(|_| "a text that is not UTF-8")?;
        // One that changes over time says it in each of its frames.
        let Fill::Text(text, len) = self.slot_of(id, slot)?.2 else {
            return Err(ANOTHER_KIND);
        };
        let bytes = to.len().saturating_mul(text.keyframes.len());
        let bytes = bytes.saturating_add(*len);
        let work = bytes.saturating_mul(TEXT_WORK);
        // To find that it says that already is cheap, but takes as much memory as another.
        self.spend(bytes)?;
        if work > self.work {
            return Err(TOO_MUCH);
        }
        let is_other = self.fill_slot(id, slot, work, |fill, out| {
            let Fill::Text(text, _) = fill else {
                return false;
            };
            let mut text = text.clone();
            // What would say something else again.
            text.expression = None;
            for frame in &mut text.keyframes {
                // ThorVG would end at a zero.
                frame.text_document.text = to.replace('\0', "");
            }
            out.push_str(&slot_to_json_string(&SlotType::Text(text)));
            true
        })?;
        if is_other {
            self.spend(work)?;
        }

        Ok(())
    }

    /// Has an image be another. If there is none it stays as it is, and the answer is so.
    pub(crate) fn set_slot_image(
        &mut self,
        id: u32,
        slot: u32,
        name: &[u8],
    ) -> Result<bool, Refused> {
        let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
        // Of another kind is wrong whether there is an image or not.
        if !matches!(self.slot_of(id, slot)?.2, Fill::Image(_)) {
            return Err(ANOTHER_KIND);
        }
        let Some(work) = self.image_work(name)? else {
            return Ok(false);
        };
        let is_other = self.fill_slot(id, slot, work, |fill, out| {
            let Fill::Image([w, h]) = *fill else {
                return false;
            };
            let mut image = ObjWriter::new(out);
            write_f32(w, image.field("w"));
            write_f32(h, image.field("h"));
            write_str(&format!("{MARK}{name}"), image.field("p"));
            image.field("e").push('0');
            image.finish();
            true
        })?;
        if is_other {
            // ThorVG reads it for each.
            self.spend(work)?;
        }

        Ok(true)
    }

    /// The slots that were filled, and whether ThorVG took what each is filled with.
    #[cfg(test)]
    pub(crate) fn filled_slots(&mut self, id: u32) -> Vec<(u16, bool)> {
        let filled = self.sprite(id).unwrap().filled.as_ref().unwrap();
        let slots = filled.slots.iter();
        slots.map(|(nth, told)| (*nth, told.code != 0)).collect()
    }

    /// Has a slot as the designer made it.
    pub(crate) fn reset_slot(&mut self, id: u32, slot: u32) -> Result<(), Refused> {
        let (nth, ..) = self.slot_of(id, slot)?;
        // One that was never filled is so already.
        if self.sprite(id)?.filled.is_some() {
            self.tell_slot(id, nth, Vec::new(), 0)?;
        }

        Ok(())
    }
}

/// Writes a property that does not move.
fn write_value(out: &mut String, value: impl FnOnce(&mut String)) {
    let mut property = ObjWriter::new(out);
    property.field("a").push('0');
    value(property.field("k"));
    property.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR: u32 = 0;
    const NUMBER: u32 = 3;
    const POINT: u32 = 4;

    fn found(json: &str) -> Vec<(String, u32)> {
        let open = Open::read(json.as_bytes());
        let slots = open.slots.iter();
        slots
            .map(|(id, fill)| (id.to_string(), fill.kind()))
            .collect()
    }

    /// Of a layer with these shapes.
    fn found_in(shapes: &str) -> Vec<(String, u32)> {
        found(&format!(r#"{{"layers":[{{"ty":4,"shapes":[{shapes}]}}]}}"#))
    }

    fn fill(id: &str) -> String {
        format!(r#"{{"ty":"fl","c":{{"sid":"{id}","k":[1,0,0]}}}}"#)
    }

    fn is(expected: &[(&str, u32)]) -> Vec<(String, u32)> {
        let expected = expected.iter();
        expected
            .map(|(id, kind)| ((*id).to_owned(), *kind))
            .collect()
    }

    /// ThorVG casts all that have an id to what the first of them is, so the kinds of the contract
    /// are not enough: to it, how opaque something is, is not a number as others are.
    #[test]
    fn an_id_is_of_one_type() {
        let two = |a: &str, b: &str| {
            let property = |of: &str| of.replace('$', r#"{"sid":"x","k":[1,2]}"#);
            found_in(&format!("{},{}", property(a), property(b)))
        };
        let of = [
            (r#"{"ty":"rd","r":$}"#, NUMBER),
            (r#"{"ty":"fl","o":$}"#, NUMBER),
            (r#"{"ty":"fl","c":$}"#, COLOR),
            (r#"{"ty":"el","p":$}"#, POINT),
            (r#"{"ty":"el","s":$}"#, POINT),
        ];
        for (a, (one, kind)) in of.iter().enumerate() {
            for (b, (other, _)) in of.iter().enumerate() {
                let expected = if a == b { is(&[("x", *kind)]) } else { is(&[]) };
                assert_eq!(two(one, other), expected, "{one} {other}");
            }
        }
        // It fills only the first of two that one object has.
        let twice = r#"{"ty":"tm","s":{"sid":"x","k":1},"e":{"sid":"x","k":1}}"#;
        assert_eq!(found_in(twice), is(&[]));
        assert_eq!(found_in(&twice.replacen("\"x\"", "\"y\"", 1)).len(), 2);
    }

    /// It knows them by a number, which two can have, and which ends at a zero.
    #[test]
    fn ids_that_thorvg_takes_for_the_same_are_none() {
        assert_eq!(hash_of("Ab"), hash_of("BA"));
        assert_eq!(hash_of("a"), hash_of("a\0b"));
        assert_ne!(hash_of("é"), hash_of("e"));
        for (one, other) in [("Ab", "BA"), ("a", "a\\u0000b")] {
            assert_eq!(found_in(&fill(one)).len(), 1);
            assert_eq!(found_in(&fill(other)).len(), 1);
            let both = format!("{},{}", fill(one), fill(other));
            assert_eq!(found_in(&both), is(&[]), "{one}");
            // Where the other cannot be filled at all.
            let mask = format!(r#"[{{"o":{{"sid":"{other}","k":1}}}}]"#);
            let json = format!(
                r#"{{"layers":[{{"masksProperties":{mask},"shapes":[{}]}}]}}"#,
                fill(one)
            );
            assert_eq!(found(&json), is(&[]), "{one}");
        }
    }

    /// It lets go of a shape that is hidden, and of the glyphs of a font that is not there, and
    /// writes to them all the same.
    #[test]
    fn what_thorvg_let_go_of_is_none() {
        let hidden = |hd: &str| {
            let group = r#"{"ty":"gr","it":[$],"hd":@}"#;
            found_in(&group.replace('$', &fill("x")).replace('@', hd))
        };
        assert_eq!(hidden("false"), is(&[("x", COLOR)]));
        for hd in ["true", "1", "null", "\"\""] {
            assert_eq!(hidden(hd), is(&[]), "{hd}");
        }
        for enabled in ["true", "false", "0"] {
            let shape = fill("x").replace("\"c\"", &format!("\"fillEnabled\":{enabled},\"c\""));
            assert_eq!(
                found_in(&shape).len(),
                usize::from(enabled == "true"),
                "{enabled}"
            );
        }
        // Of a layer it lets go of what that draws, wherever it says that it is hidden, and
        // keeps where it is.
        let text = r#""t":{"d":{"sid":"t","k":[{"t":0,"s":{"f":"F","t":"a"}}]},"a":[{"s":{"a":{"sid":"s","k":1}}}]}"#;
        let place = r#""ks":{"p":{"sid":"p","k":[1,2]}}"#;
        let layer = format!(r#"{{@{place},{text},"shapes":[{}]$}}"#, fill("x"));
        for (json, count) in [
            (layer.replace(['@', '$'], ""), 4),
            (layer.replace('@', "\"hd\":true,").replace('$', ""), 1),
            (layer.replace('@', "").replace('$', ",\"hd\":true"), 1),
        ] {
            assert_eq!(
                found(&format!(r#"{{"layers":[{json}]}}"#)).len(),
                count,
                "{json}"
            );
            let asset = format!(r#"{{"assets":[{{"id":"a","layers":[{json}]}}]}}"#);
            assert_eq!(found(&asset).len(), count, "{asset}");
        }
        // Also if it is to be seen elsewhere.
        let one = fill("x").replace("\"ty\"", "\"hd\":true,\"ty\"");
        assert_eq!(found_in(&format!("{one},{}", fill("x"))), is(&[]));

        let glyph = format!(
            r#"{{"layers":[{{"shapes":[{}]}}],"chars":[{{"data":{{"shapes":[{}]}}}}]}}"#,
            fill("x"),
            fill("x")
        );
        assert_eq!(found(&glyph), is(&[]));
        assert_eq!(found(&glyph.replacen("\"x\"", "\"y\"", 1)).len(), 1);
    }

    /// Whatever ThorVG could read in another way is as if it had no slots.
    #[test]
    fn what_can_be_read_in_two_ways_is_none() {
        // What it is comes last, which is as good, but where strings have braces.
        let last = |name: &str| {
            let shape = r#"{"nm":"$","c":{"sid":"x","k":[1,0,0]},"ty":"fl"}"#;
            found_in(&shape.replace('$', name))
        };
        assert_eq!(last("a"), is(&[("x", COLOR)]));
        for name in ["{", "}", "a {b}", "\\\"ty", "\\u0022", "ty"] {
            assert_eq!(last(name), is(&[]), "{name}");
            let first = fill("x").replace("\"c\"", &format!("\"nm\":\"{name}\",\"c\""));
            assert_eq!(found_in(&first), is(&[("x", COLOR)]), "{name}");
        }
        // One in what others start as is of nothing.
        let nested = r#"{"slots":{"y":{"p":{"sid":"$","k":1}}},"layers":[{"shapes":[@]}]}"#;
        let nested = nested.replace('@', &fill("x"));
        assert_eq!(found(&nested.replace('$', "x")), is(&[]));
        assert_eq!(found(&nested.replace('$', "z")), is(&[("x", COLOR)]));
        for twice in [
            r#"{"ty":"zz","ty":"sr","pt":{"sid":"x","k":1}}"#,
            r#"{"ty":"fl","c":{"sid":"y","sid":"x","k":[1,0,0]}}"#,
            r#"{"ty":"fl","hd\u0000":true,"c":{"sid":"x","k":[1,0,0]}}"#,
        ] {
            assert_eq!(found_in(twice), is(&[]), "{twice}");
        }
        for broken in [
            "",
            "[]",
            "{",
            r#"{"layers":7}"#,
            r#"{"layers":[{"ks":[[]]}]}"#,
        ] {
            assert_eq!(found(broken), is(&[]), "{broken}");
        }
        assert!(Open::read(b"{\"nm\":\"\xFF\"}").slots.is_empty());
        let long = fill(&"x".repeat(MAX_NAME + 1));
        assert_eq!(found_in(&long), is(&[]));
        assert_eq!(found_in(&long.replacen('x', "", 1)).len(), 1);
    }

    /// Those that say what they start as in one place, however many there are.
    #[test]
    fn many_are_found_in_no_time() {
        let count = 20_000;
        let starts: Vec<_> = (0..count)
            .map(|nth| format!(r#""{nth}":{{"p":{{"k":[1,0,0]}}}}"#))
            .collect();
        let shapes: Vec<_> = (0..count)
            .map(|nth| format!(r#"{{"ty":"fl","c":{{"sid":"{nth}"}}}}"#))
            .collect();
        let json = format!(
            r#"{{"slots":{{{}}},"layers":[{{"shapes":[{}]}}]}}"#,
            starts.join(","),
            shapes.join(",")
        );
        let start = std::time::Instant::now();
        assert_eq!(found(&json).len(), count);
        // It takes some 60 ms with no optimization, and took minutes when each was looked for.
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }
}
