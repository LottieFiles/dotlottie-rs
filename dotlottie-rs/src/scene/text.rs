use std::ffi::{CStr, CString};
use std::ptr;

use super::gradient::Gradient;
use super::held::bytes_of_text;
use super::probe::{Extent, NOWHERE};
use super::{channels, done, finite, sizes, tvg};
use super::{Kind, Refused, Scene, MAX_SIZE, NO_SUCH, TOO_LARGE};

const MAX_TEXT: usize = 1 << 16;
const BYTE_WORK: usize = 64;
const FONT_WORK: usize = 1 << 12;
const MAX_FONTS: usize = 1 << 10;
const POINTS: f32 = 0.75;
const LAST_WRAP: u32 = 4;
const NOT_SET: Refused = "a text not set";

const FONT: u8 = 1;
const LAYOUT: u8 = 1 << 1;
const TEXT: u8 = 1 << 2;
const FILL: u8 = 1 << 3;
const OUTLINE: u8 = 1 << 4;
const LISTED: u8 = 1 << 5;
const ALL: u8 = FONT | LAYOUT | TEXT | FILL | OUTLINE;

#[derive(Clone)]
pub(super) struct Text {
    text: Vec<u8>,
    most: u32,
    font: u16,
    wrap: u8,
    stale: u8,
    size: f32,
    spacing: [f32; 2],
    align: [f32; 2],
    frame: [f32; 2],
    color: u32,
    outline: f32,
    outline_color: u32,
    is_outlined: bool,
    is_measured: bool,
    lines: u32,
    high: f32,
    ink: Extent,
    taken: Option<[f32; 2]>,
}

impl Text {
    pub(super) const START: Self = Self {
        text: Vec::new(),
        most: 0,
        font: 0,
        wrap: 0,
        stale: 0,
        size: 16.0,
        spacing: [1.0; 2],
        align: [0.0; 2],
        frame: [0.0; 2],
        color: 0x0000_00FF,
        outline: 0.0,
        outline_color: 0,
        is_outlined: false,
        is_measured: false,
        lines: 0,
        high: 0.0,
        ink: NOWHERE,
        taken: None,
    };

    pub(super) fn bytes(&self) -> usize {
        bytes_of_text(self.most as usize)
    }

    fn shown(&self) -> &CStr {
        let text = CStr::from_bytes_with_nul(&self.text).unwrap_or_default();
        if self.size > 0.0 {
            text
        } else {
            c""
        }
    }

    fn high_of(&self, font: &tvg::Tvg_Text_Metrics, lines: u32) -> f32 {
        (font.advance * lines as f32 - font.linegap) * self.spacing[1]
    }

    fn outline(&self) -> f32 {
        if self.outline_color & 0xFF == 0 {
            0.0
        } else {
            self.outline
        }
    }

    unsafe fn lay_out(&self, paint: tvg::Tvg_Paint, font: &CStr, stale: u8) -> Result<(), Refused> {
        const {
            assert!(tvg::Tvg_Text_Wrap_TVG_TEXT_WRAP_NONE == 0);
            assert!(tvg::Tvg_Text_Wrap_TVG_TEXT_WRAP_CHARACTER == 1);
            assert!(tvg::Tvg_Text_Wrap_TVG_TEXT_WRAP_WORD == 2);
            assert!(tvg::Tvg_Text_Wrap_TVG_TEXT_WRAP_SMART == 3);
            assert!(tvg::Tvg_Text_Wrap_TVG_TEXT_WRAP_ELLIPSIS == 4);
        }

        unsafe {
            if stale & FONT != 0 {
                let _ = tvg::tvg_text_set_font(paint, font.as_ptr());
                if self.size > 0.0 {
                    done(tvg::tvg_text_set_size(paint, self.size * POINTS), NOT_SET)?;
                }
            }
            if stale & LAYOUT != 0 {
                let [[x, y], [w, h], [letter, line]] = [self.align, self.frame, self.spacing];
                for set in [
                    tvg::tvg_text_align(paint, x, y),
                    tvg::tvg_text_layout(paint, w, h),
                    tvg::tvg_text_spacing(paint, letter, line),
                ] {
                    done(set, NOT_SET)?;
                }
            }
            if stale & (TEXT | FONT) != 0 {
                done(
                    tvg::tvg_text_set_text(paint, self.shown().as_ptr()),
                    NOT_SET,
                )?;
            } else if stale & LAYOUT != 0 {
                done(
                    tvg::tvg_text_wrap_mode(paint, u32::from(self.wrap == 0) as _),
                    NOT_SET,
                )?;
            }
            done(tvg::tvg_text_wrap_mode(paint, self.wrap as _), NOT_SET)
        }
    }

    unsafe fn fill(&self, paint: tvg::Tvg_Paint) -> Result<(), Refused> {
        let [r, g, b, a] = channels(self.color);
        unsafe {
            if a == u8::MAX {
                return done(tvg::tvg_text_set_color(paint, r, g, b), NOT_SET);
            }
            let gradient = Gradient::flat(self.color);
            let gradient = gradient.set_on(ptr::null_mut())?;
            done(tvg::tvg_text_set_gradient(paint, gradient), NOT_SET)
        }
    }
}

pub(super) struct Font {
    asked: Box<str>,
    name: CString,
    pub(super) bytes: usize,
}

impl Font {
    pub(super) fn fallback() -> Self {
        Self {
            asked: "".into(),
            name: c"default".into(),
            bytes: 0,
        }
    }
}

fn is_font(bytes: &[u8]) -> bool {
    [b"\0\x01\0\0", b"true", b"OTTO"].map(|start| bytes.starts_with(start)) != [false; 3]
}

fn name_of(bytes: &[u8]) -> CString {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    CString::new(format!("dotlottie:{hash:016x}:{}", bytes.len())).unwrap_or_default()
}

impl Scene {
    fn text(&self, id: u32) -> Result<(usize, u16), Refused> {
        let slot = self.slot(id)?;
        match self.nodes[slot].kind {
            Kind::Text(index) => Ok((slot, index)),
            _ => Err("a node that is not a text"),
        }
    }

    pub(crate) fn create_text(&mut self, id: u32) -> Result<(), Refused> {
        self.vacant(id)?;
        let index = self
            .texts
            .put(Text::START, "more texts than a script may have")?;
        let node = self.settle(id, unsafe { tvg::tvg_text_new() })?;
        node.kind = Kind::Text(index);
        node.flags = super::HELD;
        self.rewrite(id as usize & super::SLOT_MASK as usize, index, ALL);

        Ok(())
    }

    fn rewrite(&mut self, slot: usize, index: u16, stale: u8) {
        let text = &mut self.texts[index];
        if text.stale & LISTED == 0 {
            self.rewritten.push(slot as u32);
        }
        text.stale |= stale | LISTED;
        if stale & (FONT | LAYOUT | TEXT) != 0 {
            (text.is_measured, text.taken) = (false, None);
        }
    }

    pub(crate) fn set_text(&mut self, id: u32, to: &[u8]) -> Result<(), Refused> {
        let (slot, index) = self.text(id)?;
        if to.len() > MAX_TEXT {
            return Err("a text longer than 65,536 bytes");
        }
        let text = &mut self.texts[index].text;
        if text.split_last().map_or(&[][..], |(_, text)| text) == to {
            return Ok(());
        }
        if std::str::from_utf8(to).is_err() {
            return Err("a text that is not UTF-8");
        }
        let more = to.len().saturating_sub(self.texts[index].most as usize);
        self.hold(bytes_of_text(more))?;
        self.texts[index].most += more as u32;
        let text = &mut self.texts[index].text;
        text.clear();
        text.extend(to.iter().filter(|&&byte| byte != 0));
        text.push(0);
        self.rewrite(slot, index, TEXT);

        Ok(())
    }

    pub(crate) fn set_font(&mut self, id: u32, name: &[u8], size: f32) -> Result<(), Refused> {
        let [size] = sizes([size])?;
        let (slot, index) = self.text(id)?;
        let font = self.font(name)?;
        let text = &mut self.texts[index];
        if text.font != font || text.size != size {
            (text.font, text.size) = (font, size);
            self.rewrite(slot, index, FONT);
        }

        Ok(())
    }

    fn font(&mut self, name: &[u8]) -> Result<u16, Refused> {
        let is_it = |font: &Font| font.asked.as_bytes() == name;
        if let Some(index) = self.fonts.iter().position(is_it) {
            return Ok(index as u16);
        }
        let asked = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
        if self.fonts.len() == MAX_FONTS {
            return Err("more fonts than a script may have");
        }
        self.spend(FONT_WORK)?;
        let ends = ["", ".ttf", ".otf"].into_iter();
        let mut files = ends.filter_map(|end| self.assets.get(&format!("{asked}{end}")));
        let found = files.find(|bytes| is_font(bytes));
        drop(files);
        let ruler = self.ruler()?;
        let is_there = |name: &CString| {
            let set = unsafe { tvg::tvg_text_set_font(ruler, name.as_ptr()) };
            done(set, NOT_SET).is_ok()
        };
        let len = found.as_ref().map_or(0, Vec::len);
        self.hold(len)?;
        let name = match found {
            Some(bytes) => {
                self.spend(bytes.len())?;
                let name = name_of(&bytes);
                if is_there(&name) {
                    Some(name)
                } else {
                    let loaded = unsafe {
                        tvg::tvg_font_load_data(
                            name.as_ptr(),
                            bytes.as_ptr().cast(),
                            bytes.len() as u32,
                            c"ttf".as_ptr(),
                            true,
                        )
                    };
                    done(loaded, "a font that cannot be read")
                        .ok()
                        .map(|()| name)
                }
            }
            None => CString::new(asked).ok(),
        };
        let name = name.filter(is_there);
        let index = self.fonts.len() as u16;
        self.fonts.push(Font {
            asked: asked.into(),
            name: name.unwrap_or_else(|| self.fonts[0].name.clone()),
            bytes: len,
        });

        Ok(index)
    }

    pub(crate) fn fill_text(&mut self, id: u32, color: u32) -> Result<(), Refused> {
        let (slot, index) = self.text(id)?;
        let text = &mut self.texts[index];
        if text.color != color {
            text.color = color;
            self.rewrite(slot, index, FILL);
        }

        Ok(())
    }

    pub(crate) fn set_outline(&mut self, id: u32, width: f32, color: u32) -> Result<(), Refused> {
        let [width] = sizes([width])?;
        let (slot, index) = self.text(id)?;
        let (text, to) = (&mut self.texts[index], (width.max(0.0), color));
        if (text.outline, text.outline_color) != to {
            (text.outline, text.outline_color) = to;
            self.rewrite(slot, index, OUTLINE);
        }

        Ok(())
    }

    fn arrange<T: PartialEq>(
        &mut self,
        id: u32,
        part: impl FnOnce(&mut Text) -> &mut T,
        to: T,
    ) -> Result<(), Refused> {
        let (slot, index) = self.text(id)?;
        let part = part(&mut self.texts[index]);
        if *part != to {
            *part = to;
            self.rewrite(slot, index, LAYOUT);
        }

        Ok(())
    }

    pub(crate) fn set_spacing(&mut self, id: u32, by: [f32; 2]) -> Result<(), Refused> {
        let by = sizes(by)?.map(|by| by.max(0.0));
        self.arrange(id, |text| &mut text.spacing, by)
    }

    pub(crate) fn set_align(&mut self, id: u32, to: [f32; 2]) -> Result<(), Refused> {
        let to = finite(to)?.map(|to| to.clamp(0.0, 1.0));
        self.arrange(id, |text| &mut text.align, to)
    }

    pub(crate) fn set_box(&mut self, id: u32, size: [f32; 2], wrap: u32) -> Result<(), Refused> {
        let size = sizes(size)?.map(|side| side.max(0.0));
        if wrap > LAST_WRAP {
            return Err(NO_SUCH);
        }
        self.arrange(id, |text| &mut text.frame, size)?;
        self.arrange(id, |text| &mut text.wrap, wrap as u8)
    }

    fn ruler(&mut self) -> Result<tvg::Tvg_Paint, Refused> {
        if self.ruler.is_null() {
            unsafe {
                self.ruler = tvg::tvg_text_new();
                if self.ruler.is_null() {
                    return Err("no memory for a text");
                }
                tvg::tvg_paint_ref(self.ruler);
            }
        }
        Ok(self.ruler)
    }

    fn measured(&mut self, index: u16) -> Result<&Text, Refused> {
        if !self.texts[index].is_measured {
            self.spend(BYTE_WORK * (1 + self.texts[index].text.len()))?;
            let ruler = self.ruler()?;
            let text = &mut self.texts[index];
            let font = &self.fonts[usize::from(text.font)].name;
            let (mut x, mut y, mut w, mut h) = (0.0, 0.0, 0.0, 0.0);
            let (has_ink, metrics) = unsafe {
                text.lay_out(ruler, font, FONT | LAYOUT | TEXT)?;
                text.lines = tvg::tvg_text_line_count(ruler);
                let boxed = tvg::tvg_paint_get_aabb(ruler, &mut x, &mut y, &mut w, &mut h);
                let mut metrics = std::mem::zeroed::<tvg::Tvg_Text_Metrics>();
                let is_known = tvg::tvg_text_get_text_metrics(ruler, &mut metrics);
                (
                    done(boxed, NOT_SET).is_ok(),
                    done(is_known, NOT_SET).ok().map(|()| metrics),
                )
            };
            let is_drawn = text.size > 0.0 && metrics.is_some();
            text.ink = if has_ink && is_drawn && w.is_finite() && h.is_finite() {
                [x, y, x + w, y + h]
            } else {
                NOWHERE
            };
            text.high = metrics
                .filter(|_| is_drawn)
                .map_or(0.0, |of| text.high_of(&of, text.lines));
            text.is_measured = true;
        }

        Ok(&self.texts[index])
    }

    pub(crate) fn line_count(&mut self, id: u32) -> Result<u32, Refused> {
        let (_, index) = self.text(id)?;
        Ok(self.measured(index)?.lines)
    }

    pub(crate) fn measure(&mut self, id: u32) -> Result<[f32; 2], Refused> {
        let (_, index) = self.text(id)?;
        let text = &self.texts[index];
        if let Some(taken) = text.taken {
            return Ok(taken);
        }
        let is_broken = text.wrap != 0 && text.frame[0] > 0.0;
        let taken = if is_broken || text.size <= 0.0 {
            None
        } else {
            self.advance(index)?
        };
        let taken = match taken {
            Some(taken) => taken,
            None => {
                let text = self.measured(index)?;
                [(text.ink[2] - text.ink[0]).max(0.0), text.high]
            }
        };
        self.texts[index].taken = Some(taken);

        Ok(taken)
    }

    fn advance(&mut self, index: u16) -> Result<Option<[f32; 2]>, Refused> {
        const EDGE: u8 = b'|';

        self.spend(BYTE_WORK * (1 + self.texts[index].text.len()))?;
        let ruler = self.ruler()?;
        let mut edged = std::mem::take(&mut self.edged);
        edged.clear();
        let text = &self.texts[index];
        for line in text.shown().to_bytes().split(|&byte| byte == b'\n') {
            edged.push(EDGE);
            edged.extend_from_slice(line);
            edged.extend([EDGE, b'\n']);
        }
        edged.pop();
        edged.push(0);
        let edged = Text {
            text: edged,
            font: text.font,
            size: text.size,
            spacing: text.spacing,
            ..Text::START
        };
        let font = &self.fonts[usize::from(text.font)].name;
        let (mut x, mut y, mut w, mut h) = (0.0, 0.0, 0.0, 0.0);
        let (lines, known, font, edge) = unsafe {
            let mut font_of = std::mem::zeroed::<tvg::Tvg_Text_Metrics>();
            let mut edge = std::mem::zeroed::<tvg::Tvg_Glyph_Metrics>();
            edged.lay_out(ruler, font, FONT | LAYOUT | TEXT)?;
            let name = c"|".as_ptr();
            let known = [
                tvg::tvg_paint_get_aabb(ruler, &mut x, &mut y, &mut w, &mut h),
                tvg::tvg_text_get_text_metrics(ruler, &mut font_of),
                tvg::tvg_text_get_glyph_metrics(ruler, name, &mut edge, ptr::null_mut()),
            ];
            (tvg::tvg_text_line_count(ruler), known, font_of, edge)
        };
        let high = edged.high_of(&font, lines);
        let ink = edge.max.x - edge.min.x;
        let edges = edge.advance * edged.spacing[0] + ink;
        self.edged = edged.text;
        let is_known = known.map(|of| done(of, NOT_SET).is_ok()) == [true; 3];

        Ok((is_known && ink > 0.0 && w.is_finite()).then(|| [(w - edges).max(0.0), high]))
    }

    pub(super) fn text_extent(&mut self, index: u16) -> Result<Extent, Refused> {
        let text = self.measured(index)?;
        let half = text.outline() / 2.0;
        let [left, top, right, bottom] = text.ink;

        Ok([left - half, top - half, right + half, bottom + half])
    }

    pub(super) fn copy_text(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let len = self.texts[index].text.len();
        self.spend(len)?;
        self.hold(bytes_of_text(len))?;
        let mut text = self.texts[index].clone();
        (text.most, text.stale, text.is_outlined) = (len as u32, 0, false);
        let is_measured = text.is_measured;
        let copy = self.texts.put(text, "more texts than a script may have")?;
        self.rewrite(slot, copy, ALL);
        self.texts[copy].is_measured = is_measured;

        Ok(copy)
    }

    pub(super) fn set_texts(&mut self) -> Result<(), Refused> {
        let mut rewritten = std::mem::take(&mut self.rewritten);
        for slot in rewritten.drain(..) {
            let Kind::Text(index) = self.nodes[slot as usize].kind else {
                continue;
            };
            let mut stale = std::mem::take(&mut self.texts[index].stale);
            if stale & LISTED == 0 {
                continue;
            }
            let text = &self.texts[index];
            if stale & (FONT | LAYOUT | TEXT) != 0 {
                let [letter, line] = text.spacing;
                let most = text.text.len() as f32 * text.size * letter.max(line).max(1.0);
                self.spend(BYTE_WORK * (1 + self.texts[index].text.len()))?;
                if most * 4.0 > MAX_SIZE {
                    let extent = self.measured(index)?.ink;
                    if extent != NOWHERE && extent.iter().any(|side| side.abs() > MAX_SIZE) {
                        return Err(TOO_LARGE);
                    }
                }
            }
            let text = &self.texts[index];
            if stale & FONT != 0 {
                stale |= LAYOUT | FILL | if text.outline() > 0.0 { OUTLINE } else { 0 };
            }
            let paint = self.nodes[slot as usize].paint;
            let font = &self.fonts[usize::from(text.font)].name;
            unsafe {
                if stale & (FONT | LAYOUT | TEXT) != 0 {
                    text.lay_out(paint, font, stale)?;
                }
                if stale & FILL != 0 {
                    text.fill(paint)?;
                }
                if stale & OUTLINE != 0 {
                    let [r, g, b, _] = channels(text.outline_color);
                    let width = text.outline().max(f32::MIN_POSITIVE);
                    if text.is_outlined || text.outline() > 0.0 {
                        done(tvg::tvg_text_set_outline(paint, width, r, g, b), NOT_SET)?;
                        self.texts[index].is_outlined = true;
                    }
                }
            }
            self.move_anew(slot as usize);
        }
        self.rewritten = rewritten;

        Ok(())
    }
}
