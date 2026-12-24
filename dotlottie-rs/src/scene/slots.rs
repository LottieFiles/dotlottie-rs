//! What the designer of an animation left open: its slots, which a script fills, and the
//! moments that have a name.
//!
//! ThorVG makes all of an animation anew for a slot, so it is told once a frame, however
//! often the script set any: see [`Scene::set_frames`]. It has each slot by itself, as it
//! reads what it is told, an image too, whenever that is told again.

use std::collections::btree_map::{BTreeMap, Entry};
use std::ffi::CStr;

use super::{channels, sizes, tvg};
use super::{Refused, Scene};
use crate::json::{write_f32, write_seq, write_str, ObjWriter, Value};
use crate::renderer::slots::{slot_to_json_string, text_slot_from_json, SlotType, TextSlot};

/// What a byte of an animation takes to be looked through, as steps.
const BYTE_WORK: usize = 16;
/// And one of a text to be laid out.
const TEXT_WORK: usize = 64;
const MAX_TEXT: usize = 1 << 16;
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
    /// All that the designer set of it.
    Text(TextSlot),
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
            Self::Text(_) => 1,
            Self::Image(_) => 2,
            Self::Number => 3,
            Self::Point => 4,
        }
    }

    /// What the property that is at `key` is filled with. `None` for what no script fills.
    fn of(property: &Value, key: &str) -> Option<Self> {
        match key {
            "assets" => {
                let sides = ["w", "h"].map(|side| property.f32_field(side).unwrap_or_default());
                let is_image =
                    property.str_field("p").is_some() && property.get("layers").is_none();
                (is_image && sides != [0.0; 2]).then_some(Self::Image(sides))
            }
            "d" => {
                // ThorVG looks for the font that each names.
                let text = text_slot_from_json(property)?;
                let mut texts = text.keyframes.iter().map(|frame| &frame.text_document);
                texts
                    .all(|text| text.font_name.is_some())
                    .then_some(Self::Text(text))
            }
            _ => {
                let value = property.get("k")?;
                // Of one that moves it is what it starts as.
                let start = value.as_array().and_then(<[_]>::first);
                let value = start.and_then(|frame| frame.get("s")).unwrap_or(value);
                let count = match value.as_array() {
                    Some(numbers) if numbers.iter().all(Value::is_number) => numbers.len(),
                    None if value.is_number() => 1,
                    _ => return None,
                };
                match (key, count) {
                    (_, 1) => Some(Self::Number),
                    ("c" | "fc" | "sc", 3 | 4) => Some(Self::Color),
                    ("a" | "e" | "p" | "s", 2 | 3) => Some(Self::Point),
                    _ => None,
                }
            }
        }
    }
}

/// Where a property is.
#[derive(Clone, Copy)]
struct At<'v> {
    key: &'v str,
    /// What the object it is in is at, and says it is.
    within: &'v str,
    ty: &'v str,
    is_in_mask: bool,
}

impl At<'_> {
    /// Whether ThorVG can have the property filled. There are others that it knows as slots.
    /// Of most of them it does not know whose they are, and of some it has no way to read
    /// what they are to be: either ends the process.
    fn is_open(self) -> bool {
        let is_known = match self.key {
            // The points and the radius of a star.
            "pt" | "or" => self.ty == "sr",
            "r" => self.ty != "zz",
            "a" | "c" | "d" | "e" | "eo" | "fc" | "fo" | "h" | "ir" | "is" | "ls" | "ml" | "ne"
            | "o" | "os" | "p" | "s" | "sa" | "sc" | "sk" | "sm" | "so" | "sw" | "t" | "tm"
            | "w" | "xe" | "assets" => true,
            _ => false,
        };
        // What the letters of a text turn about, which it does not know.
        let is_of_letters = [self.within, self.key] == ["a"; 2];
        // Within a place is how a text follows a path.
        is_known && !is_of_letters && !self.is_in_mask && self.within != "p"
    }
}

/// The slots there are, by their ids. One that is not to be filled is `None`.
type Found = BTreeMap<Box<str>, Option<Fill>>;

/// Looks for slots in `value`, which is at `at`. `starts` are what those are that say so
/// in one place for all of the animation.
fn look<'v>(value: &'v Value, at: At<'v>, starts: Option<&Value>, found: &mut Found) {
    match value {
        Value::Array(items) => {
            for item in items {
                look(item, at, starts, found);
            }
        }
        Value::Object(fields) => {
            if let Some(id) = value.str_field("sid") {
                let start = starts.and_then(|of| of.get(id)?.get("p")).unwrap_or(value);
                let fill = Fill::of(start, at.key).filter(|_| at.is_open());
                let kind = |fill: &Option<Fill>| fill.as_ref().map(Fill::kind);
                match found.entry(id.into()) {
                    Entry::Vacant(slot) => {
                        slot.insert(fill);
                    }
                    // ThorVG fills all that have the id, as if each were what the first is.
                    Entry::Occupied(mut slot) => {
                        if kind(slot.get()) != kind(&fill) {
                            slot.insert(None);
                        }
                    }
                }
            }
            let ty = value.str_field("ty").unwrap_or_default();
            for (key, field) in fields {
                // Those of an effect are not known to ThorVG.
                if key == "ef" {
                    continue;
                }
                let at = At {
                    key,
                    within: at.key,
                    ty,
                    is_in_mask: at.is_in_mask || key == "masksProperties",
                };
                look(field, at, starts, found);
            }
        }
        _ => {}
    }
}

impl Open {
    fn read(data: &[u8]) -> Self {
        let json = std::str::from_utf8(data).ok();
        let Some(json) = json.and_then(|json| Value::parse(json).ok()) else {
            return Self::default();
        };
        let mut found = Found::new();
        for (key, field) in json.as_object().unwrap_or_default() {
            if matches!(&**key, "assets" | "layers") {
                let at = At {
                    key,
                    within: "",
                    ty: "",
                    is_in_mask: false,
                };
                look(field, at, json.get("slots"), &mut found);
            }
        }
        let slots = found.into_iter().filter_map(|(id, fill)| Some((id, fill?)));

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
            slots: slots.take(1 << NTH_BITS).collect(),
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

    /// Fills a slot with what `write` makes of what it is, if that is of the kind to be.
    /// Whether it was filled with something else.
    fn fill_slot(
        &mut self,
        id: u32,
        slot: u32,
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

        self.tell_slot(id, nth, json.into_bytes())
    }

    fn tell_slot(&mut self, id: u32, nth: u16, json: Vec<u8>) -> Result<bool, Refused> {
        let filled = self.sprite(id)?.filled.get_or_insert_default();
        let told = filled.slots.entry(nth).or_default();
        let is_other = told.json != json;
        if is_other {
            (told.json, told.is_stale) = (json, true);
            filled.is_stale = true;
        }

        Ok(is_other)
    }

    pub(crate) fn set_slot_color(&mut self, id: u32, slot: u32, to: u32) -> Result<(), Refused> {
        let [r, g, b, _] = channels(to).map(|channel| f32::from(channel) / 255.0);
        self.fill_slot(id, slot, |fill, out| {
            write_value(out, |out| {
                write_seq(out, &[r, g, b], |of, out| write_f32(*of, out))
            });
            matches!(fill, Fill::Color)
        })?;

        Ok(())
    }

    pub(crate) fn set_slot_number(&mut self, id: u32, slot: u32, to: f32) -> Result<(), Refused> {
        let [to] = sizes([to])?;
        self.fill_slot(id, slot, |fill, out| {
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
        self.fill_slot(id, slot, |fill, out| {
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
        self.spend(TEXT_WORK * to.len())?;
        self.fill_slot(id, slot, |fill, out| {
            let Fill::Text(text) = fill else {
                return false;
            };
            let mut text = text.clone();
            for frame in &mut text.keyframes {
                // ThorVG would end at a zero.
                frame.text_document.text = to.replace('\0', "");
            }
            out.push_str(&slot_to_json_string(&SlotType::Text(text)));
            true
        })?;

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
        let is_other = self.fill_slot(id, slot, |fill, out| {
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
            self.tell_slot(id, nth, Vec::new())?;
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
