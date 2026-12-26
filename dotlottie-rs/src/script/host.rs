//! What a script's calls do: reads its tape and has the scene do it.

use super::contract::{self, Call, FAR, MISSING, STOP};
use super::inputs::{InputValue, Inputs, Kind as Of, OTHER_KIND};
#[cfg(not(target_arch = "wasm32"))]
use super::mailbox::{self, ANSWER, IDS, IDS_LEN, TAPE_END, TAPE_LEN};
use super::mailbox::{MAX_ANSWER, MAX_IDS};
use super::system::{self, Log};
use super::workers::Workers;
use crate::scene::{finite, Along, Effect, Kind, Refused, Scene, TOO_MANY};
use crate::sound::Sounds;

#[cfg(feature = "script-gpu")]
use crate::gpu::Gpu;
#[cfg(not(feature = "script-gpu"))]
use crate::no_gpu::Gpu;

pub(crate) const OUTSIDE: Refused = "an address outside the script's memory";
const NO_INPUTS: Refused = "an input, and has none";
const CUT: Refused = "a tape that ends early";
const NOT_THERE: Refused = "a call of what this player does not have";
/// The most bytes of a name, of a call that costs the script the same for any.
const MAX_NAME: u32 = 1024;
const MAX_JOBS: u32 = u16::MAX as u32;

/// The memory that is the script's own, by the addresses it knows.
pub(crate) trait Memory {
    /// `len` bytes at `at`, which may be copied to `scratch`.
    fn read<'a>(&'a self, at: u32, len: u32, scratch: &'a mut Vec<u32>) -> Option<&'a [u8]>;
}

/// What the host answers a call.
#[derive(Default)]
pub(crate) struct Answer {
    /// What the script is answered, or 0.
    pub(crate) number: u32,
    /// What is posted in the mailbox instead, if anything.
    pub(crate) words: Option<[u32; MAX_ANSWER]>,
    /// How many jobs the script is to have run before it goes on.
    pub(crate) jobs: u32,
    /// The input that the script made room for, and where.
    pub(crate) copy: Option<Copied>,
    /// The same of what a worker answered.
    pub(crate) message: Option<Taken>,
}

/// What a worker answered, on its way to a script's memory.
#[derive(Clone, Copy)]
pub(crate) struct Taken {
    pub(crate) worker: u32,
    pub(crate) len: u32,
    /// By the addresses the script knows.
    pub(crate) at: u32,
}

/// A text or a list on its way to a script's memory.
#[derive(Clone, Copy)]
pub(crate) struct Copied {
    input: u32,
    of: Of,
    count: u32,
    /// By the addresses the script knows.
    pub(crate) at: u32,
}

/// A call that is to be done at once, as it was read from the tape: one whose lists
/// did not fit there, or that asks for something.
pub(crate) struct Far {
    call: Call,
    args: [u32; 8],
}

pub(crate) struct Host {
    pub(crate) scene: Scene,
    pub(crate) sounds: Sounds,
    /// After the scene, which may show what is in it.
    pub(crate) gpu: Gpu,
    /// The script's, while it runs.
    pub(crate) inputs: Option<Box<Inputs>>,
    pub(crate) workers: Workers,
    log: Log,
    seed: u32,
    /// Which function the script was stopped for, of those that this player does not have.
    pub(crate) missed: Option<u32>,
    /// The ids in the mailbox, in its order, and after how many of them are
    /// left: the tape says which were taken.
    ids: Vec<u32>,
    scratch: [Vec<u32>; 2],
    #[cfg(feature = "script-bench")]
    pub(crate) counts: super::bench::Counts,
}

/// Reads one call's numbers off the tape: as many as are named.
#[inline(always)]
fn take<const N: usize>(tape: &mut &[u8]) -> Result<[u32; N], Refused> {
    let (words, rest) = tape.split_at_checked(4 * N).ok_or(CUT)?;
    *tape = rest;

    Ok(std::array::from_fn(|nth| {
        let at = 4 * nth;
        u32::from_le_bytes([words[at], words[at + 1], words[at + 2], words[at + 3]])
    }))
}

/// Reads a list of bytes off the tape.
#[inline(always)]
fn take_bytes<'t>(tape: &mut &'t [u8], len: u32) -> Result<&'t [u8], Refused> {
    let len = len as usize;
    let (bytes, rest) = tape.split_at_checked(len.next_multiple_of(4)).ok_or(CUT)?;
    *tape = rest;

    Ok(&bytes[..len])
}

/// Reads a list of numbers of four bytes off the tape, as bytes.
#[inline(always)]
fn take_words<'t>(tape: &mut &'t [u8], len: u32) -> Result<&'t [u8], Refused> {
    take_bytes(tape, len.checked_mul(4).ok_or(CUT)?)
}

/// The numbers `bytes` are.
#[inline(always)]
fn floats(bytes: &[u8]) -> Result<&[f32], Refused> {
    // SAFETY: any bits are an `f32`.
    let (before, floats, _) = unsafe { bytes.align_to::<f32>() };
    if before.is_empty() {
        Ok(floats)
    } else {
        Err("numbers at an address that is not a multiple of 4")
    }
}

/// The stops of a gradient that `bytes` are: where each is, and its colour.
#[inline(always)]
fn stops(bytes: &[u8]) -> impl ExactSizeIterator<Item = (f32, u32)> + Clone + '_ {
    let pairs = bytes.as_chunks().0.as_chunks().0.iter();
    pairs.map(|[offset, color]| (f32::from_le_bytes(*offset), u32::from_le_bytes(*color)))
}

/// The length of a name, if a name may be as long.
fn named(len: u32) -> Result<u32, Refused> {
    if len > MAX_NAME {
        return Err("a name longer than 1,024 bytes");
    }
    Ok(len)
}

/// The words of an answer that is two numbers.
fn sized([w, h]: [f32; 2]) -> [u32; MAX_ANSWER] {
    [w.to_bits(), h.to_bits(), 0, 0, 0]
}

fn lent(inputs: &mut Option<Box<Inputs>>) -> Result<&mut Inputs, Refused> {
    inputs.as_deref_mut().ok_or(NO_INPUTS)
}

#[inline(never)]
fn set_text(inputs: &mut Inputs, input: u32, text: &[u8]) -> Result<(), Refused> {
    let text = std::str::from_utf8(text).map_err(|_| "a text that is not UTF-8")?;

    inputs.set_by_script(input, InputValue::Text(text))
}

impl Host {
    pub(crate) fn new(scene: Scene, sounds: Sounds, log: Log, seed: u32) -> Self {
        Self {
            scene,
            sounds,
            gpu: Gpu::default(),
            inputs: None,
            workers: Workers::default(),
            log,
            seed,
            missed: None,
            ids: Vec::new(),
            scratch: Default::default(),
            #[cfg(feature = "script-bench")]
            counts: Default::default(),
        }
    }

    /// Does what is on `tape`, which starts at a multiple of 4. A call that is for
    /// [`Host::far`] is the last, and is handed back.
    pub(crate) fn replay(&mut self, tape: &[u8]) -> Result<Option<Far>, Refused> {
        #[cfg(feature = "script-bench")]
        self.counts.add(tape);
        let mut tape = tape;
        while !tape.is_empty() {
            let [index] = take(&mut tape)?;
            let Some(call) = Call::of(index) else {
                return self.read_far(index, tape).map(Some);
            };
            match call {
                Call::NodeSetPosition => {
                    let [id, at @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_position(id, at.map(f32::from_bits))?;
                }
                Call::NodeSetTransform => {
                    let [id, matrix @ ..] = take::<7>(&mut tape)?;
                    self.scene.set_transform(id, matrix.map(f32::from_bits))?;
                }
                Call::NodeNew => {
                    let [kind, id] = take(&mut tape)?;
                    self.given(id)?;
                    match kind {
                        0 => self.scene.create(id, Kind::Group)?,
                        1 => self.scene.create(id, Kind::Shape)?,
                        2 => self.scene.create_text(id)?,
                        3 => self.scene.create_picture(id)?,
                        4 => self.scene.create_animation(id)?,
                        _ => return Err("a kind of node there is not"),
                    }
                }
                Call::InputsSetNumber => {
                    let [id, number] = take(&mut tape)?;
                    let value = InputValue::Number(f32::from_bits(number));
                    lent(&mut self.inputs)?.set_by_script(id, value)?;
                }
                Call::InputsSetBoolean => {
                    let [id, is] = take(&mut tape)?;
                    let value = InputValue::Boolean(is != 0);
                    lent(&mut self.inputs)?.set_by_script(id, value)?;
                }
                Call::InputsSetColor => {
                    let [id, color] = take(&mut tape)?;
                    lent(&mut self.inputs)?.set_by_script(id, InputValue::Color(color))?;
                }
                Call::InputsSetChoice => {
                    let [id, choice] = take(&mut tape)?;
                    lent(&mut self.inputs)?.set_by_script(id, InputValue::Choice(choice))?;
                }
                Call::InputsSetText => {
                    let [id, len] = take(&mut tape)?;
                    let text = take_bytes(&mut tape, len)?;
                    set_text(lent(&mut self.inputs)?, id, text)?;
                }
                Call::InputsSetNumbers => {
                    let [id, len] = take(&mut tape)?;
                    let numbers = InputValue::Numbers(floats(take_words(&mut tape, len)?)?);
                    lent(&mut self.inputs)?.set_by_script(id, numbers)?;
                }
                Call::InputsFire => {
                    let [id] = take(&mut tape)?;
                    lent(&mut self.inputs)?.fire_by_script(id)?;
                }
                Call::NodeDrop => {
                    let [id] = take(&mut tape)?;
                    self.scene.release(id)?;
                }
                Call::NodeAdd => {
                    let [parent, child] = take(&mut tape)?;
                    self.scene.add(parent, child)?;
                }
                Call::NodeDetach => {
                    let [id] = take(&mut tape)?;
                    self.scene.detach(id)?;
                }
                Call::ShapeClear => {
                    let [id] = take(&mut tape)?;
                    self.scene.clear_path(id)?;
                }
                Call::ShapeRect => {
                    let [id, rect @ ..] = take::<6>(&mut tape)?;
                    self.scene.rect(id, rect.map(f32::from_bits))?;
                }
                Call::ShapeFill => {
                    let [id, color] = take(&mut tape)?;
                    self.scene.fill(id, color)?;
                }
                Call::ShapeSetPath => {
                    let [id, verbs, points] = take(&mut tape)?;
                    let verbs = take_bytes(&mut tape, verbs)?;
                    let points = take_words(&mut tape, points)?;
                    self.scene.set_path(id, verbs, floats(points)?)?;
                }
                Call::ShapeMoveTo => {
                    let [id, to @ ..] = take::<3>(&mut tape)?;
                    self.scene.move_to(id, to.map(f32::from_bits))?;
                }
                Call::ShapeLineTo => {
                    let [id, to @ ..] = take::<3>(&mut tape)?;
                    self.scene.line_to(id, to.map(f32::from_bits))?;
                }
                Call::ShapeCubicTo => {
                    let [id, points @ ..] = take::<7>(&mut tape)?;
                    self.scene.cubic_to(id, points.map(f32::from_bits))?;
                }
                Call::ShapeClose => {
                    let [id] = take(&mut tape)?;
                    self.scene.close(id)?;
                }
                Call::ShapeEllipse => {
                    let [id, ellipse @ ..] = take::<5>(&mut tape)?;
                    self.scene.ellipse(id, ellipse.map(f32::from_bits))?;
                }
                Call::ShapeFillGradient => {
                    let [id, gradient] = take(&mut tape)?;
                    self.scene.fill_gradient(id, gradient)?;
                }
                Call::ShapeSetFillRule => {
                    let [id, rule] = take(&mut tape)?;
                    self.scene.set_fill_rule(id, rule)?;
                }
                Call::ShapeStroke => {
                    let [id, width, color] = take(&mut tape)?;
                    self.scene.stroke(id, f32::from_bits(width), color)?;
                }
                Call::ShapeStrokeGradient => {
                    let [id, width, gradient] = take(&mut tape)?;
                    let width = f32::from_bits(width);
                    self.scene.stroke_gradient(id, width, gradient)?;
                }
                Call::ShapeSetStrokeStyle => {
                    let [id, cap, join, limit] = take(&mut tape)?;
                    let limit = f32::from_bits(limit);
                    self.scene.set_stroke_style(id, [cap, join], limit)?;
                }
                Call::ShapeSetStrokeFirst => {
                    let [id, is_first] = take(&mut tape)?;
                    self.scene.set_stroke_first(id, is_first != 0)?;
                }
                Call::ShapeSetDash => {
                    let [id, pattern, offset] = take(&mut tape)?;
                    let pattern = take_words(&mut tape, pattern)?;
                    let offset = f32::from_bits(offset);
                    self.scene.set_dash(id, floats(pattern)?, offset)?;
                }
                Call::ShapeSetTrim => {
                    let [id, begin, end, is_together] = take(&mut tape)?;
                    let ends = [begin, end].map(f32::from_bits);
                    self.scene.set_trim(id, ends, is_together != 0)?;
                }
                Call::GradientLinear => {
                    let [line @ .., id] = take::<5>(&mut tape)?;
                    self.given(id)?;
                    let line = Along::Line(line.map(f32::from_bits));
                    self.scene.create_gradient(id, line)?;
                }
                Call::GradientRadial => {
                    let [radius @ .., id] = take::<7>(&mut tape)?;
                    self.given(id)?;
                    let radius = Along::Radius(radius.map(f32::from_bits));
                    self.scene.create_gradient(id, radius)?;
                }
                Call::GradientConic => {
                    let [turn @ .., id] = take::<4>(&mut tape)?;
                    self.given(id)?;
                    let turn = Along::Turn(turn.map(f32::from_bits));
                    self.scene.create_gradient(id, turn)?;
                }
                Call::GradientDrop => {
                    let [id] = take(&mut tape)?;
                    self.scene.release_gradient(id)?;
                }
                Call::GradientSetStops => {
                    let [id, count] = take(&mut tape)?;
                    let pairs = take_bytes(&mut tape, count.checked_mul(8).ok_or(CUT)?)?;
                    self.scene.set_stops(id, stops(pairs))?;
                }
                Call::GradientSetSpread => {
                    let [id, spread] = take(&mut tape)?;
                    self.scene.set_spread(id, spread)?;
                }
                Call::GradientSetTransform => {
                    let [id, matrix @ ..] = take::<7>(&mut tape)?;
                    let matrix = matrix.map(f32::from_bits);
                    self.scene.set_gradient_transform(id, matrix)?;
                }
                Call::NodeSetRotation => {
                    let [id, radians] = take(&mut tape)?;
                    self.scene.set_rotation(id, f32::from_bits(radians))?;
                }
                Call::NodeSetScale => {
                    let [id, by @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_scale(id, by.map(f32::from_bits))?;
                }
                Call::NodeSetPivot => {
                    let [id, at @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_pivot(id, at.map(f32::from_bits))?;
                }
                Call::NodeSetOpacity => {
                    let [id, opacity] = take(&mut tape)?;
                    self.scene.set_opacity(id, f32::from_bits(opacity))?;
                }
                Call::NodeSetVisible => {
                    let [id, is_visible] = take(&mut tape)?;
                    self.scene.set_visible(id, is_visible != 0)?;
                }
                Call::NodeSetBlend => {
                    let [id, blend] = take(&mut tape)?;
                    self.scene.set_blend(id, blend)?;
                }
                Call::NodeInsertBefore => {
                    let [parent, child, sibling] = take(&mut tape)?;
                    self.scene.insert_before(parent, child, sibling)?;
                }
                Call::NodeSetClip => {
                    let [id, is_some, clip] = take(&mut tape)?;
                    self.scene.set_clip(id, (is_some != 0).then_some(clip))?;
                }
                Call::NodeSetMask => {
                    let [id, is_some, source, mask] = take(&mut tape)?;
                    let source = (is_some != 0).then_some(source);
                    self.scene.set_mask(id, source, mask)?;
                }
                Call::NodeDuplicate => {
                    let [id, copy] = take(&mut tape)?;
                    self.given(copy)?;
                    self.scene.duplicate(id, copy)?;
                }
                Call::EffectsClear => {
                    let [id] = take(&mut tape)?;
                    self.scene.clear_effects(id)?;
                }
                Call::EffectsBlur => {
                    let [id, sigma] = take(&mut tape)?;
                    let sigma = f32::from_bits(sigma);
                    self.scene.add_effect(id, Effect::Blur { sigma })?;
                }
                Call::EffectsMotionBlur => {
                    let [id, by @ ..] = take::<3>(&mut tape)?;
                    let [distance, radians] = by.map(f32::from_bits);
                    let effect = Effect::MotionBlur { distance, radians };
                    self.scene.add_effect(id, effect)?;
                }
                Call::EffectsDropShadow => {
                    let [id, color, by @ ..] = take::<5>(&mut tape)?;
                    let [radians, distance, sigma] = by.map(f32::from_bits);
                    let effect = Effect::DropShadow {
                        color,
                        radians,
                        distance,
                        sigma,
                    };
                    self.scene.add_effect(id, effect)?;
                }
                Call::EffectsFill => {
                    let [id, color] = take(&mut tape)?;
                    self.scene.add_effect(id, Effect::Fill { color })?;
                }
                Call::EffectsTint => {
                    let [id, black, white, intensity] = take(&mut tape)?;
                    let effect = Effect::Tint {
                        black,
                        white,
                        intensity: f32::from_bits(intensity),
                    };
                    self.scene.add_effect(id, effect)?;
                }
                Call::EffectsTritone => {
                    let [id, shadow, midtone, highlight, intensity] = take(&mut tape)?;
                    let effect = Effect::Tritone {
                        shadow,
                        midtone,
                        highlight,
                        intensity: f32::from_bits(intensity),
                    };
                    self.scene.add_effect(id, effect)?;
                }
                Call::TextSetText => {
                    let [id, len] = take(&mut tape)?;
                    let text = take_bytes(&mut tape, len)?;
                    self.scene.set_text(id, text)?;
                }
                Call::TextSetFont => {
                    let [id, len, size] = take(&mut tape)?;
                    let name = take_bytes(&mut tape, named(len)?)?;
                    self.scene.set_font(id, name, f32::from_bits(size))?;
                }
                Call::TextFill => {
                    let [id, color] = take(&mut tape)?;
                    self.scene.fill_text(id, color)?;
                }
                Call::TextFillGradient => {
                    let [id, gradient] = take(&mut tape)?;
                    self.scene.fill_text_gradient(id, gradient)?;
                }
                Call::TextSetOutline => {
                    let [id, width, color] = take(&mut tape)?;
                    self.scene.set_outline(id, f32::from_bits(width), color)?;
                }
                Call::TextSetItalic => {
                    let [id, shear] = take(&mut tape)?;
                    self.scene.set_italic(id, f32::from_bits(shear))?;
                }
                Call::TextSetSpacing => {
                    let [id, by @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_spacing(id, by.map(f32::from_bits))?;
                }
                Call::TextSetAlign => {
                    let [id, to @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_align(id, to.map(f32::from_bits))?;
                }
                Call::TextSetBox => {
                    let [id, w, h, wrap] = take(&mut tape)?;
                    self.scene.set_box(id, [w, h].map(f32::from_bits), wrap)?;
                }
                Call::PictureSetPixels => {
                    let [id, w, h, len] = take(&mut tape)?;
                    let pixels = take_bytes(&mut tape, len)?;
                    self.scene.set_pixels(id, [w, h], pixels)?;
                }
                Call::PictureSetSize => {
                    let [id, size @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_size(id, size.map(f32::from_bits))?;
                }
                Call::PictureSetFilter => {
                    let [id, filter] = take(&mut tape)?;
                    self.scene.set_filter(id, filter)?;
                }
                Call::AnimationPlay => {
                    let [id] = take(&mut tape)?;
                    self.scene.play(id)?;
                }
                Call::AnimationPause => {
                    let [id] = take(&mut tape)?;
                    self.scene.pause(id)?;
                }
                Call::AnimationSetFrame => {
                    let [id, frame] = take(&mut tape)?;
                    self.scene.set_frame(id, f32::from_bits(frame))?;
                }
                Call::AnimationSetSpeed => {
                    let [id, speed] = take(&mut tape)?;
                    self.scene.set_speed(id, f32::from_bits(speed))?;
                }
                Call::AnimationSetLooping => {
                    let [id, is_looping] = take(&mut tape)?;
                    self.scene.set_looping(id, is_looping != 0)?;
                }
                Call::AnimationSetSegment => {
                    let [id, ends @ ..] = take::<3>(&mut tape)?;
                    self.scene.set_segment(id, ends.map(f32::from_bits))?;
                }
                Call::SlotsSetColor => {
                    let [id, slot, color] = take(&mut tape)?;
                    self.scene.set_slot_color(id, slot, color)?;
                }
                Call::SlotsSetText => {
                    let [id, slot, len] = take(&mut tape)?;
                    let text = take_bytes(&mut tape, len)?;
                    self.scene.set_slot_text(id, slot, text)?;
                }
                Call::SlotsSetNumber => {
                    let [id, slot, number] = take(&mut tape)?;
                    let number = f32::from_bits(number);
                    self.scene.set_slot_number(id, slot, number)?;
                }
                Call::SlotsSetPoint => {
                    let [id, slot, to @ ..] = take::<4>(&mut tape)?;
                    self.scene
                        .set_slot_point(id, slot, to.map(f32::from_bits))?;
                }
                Call::SlotsReset => {
                    let [id, slot] = take(&mut tape)?;
                    self.scene.reset_slot(id, slot)?;
                }
                Call::SoundPlay => {
                    let [sound, delay, id] = take(&mut tape)?;
                    self.given(id)?;
                    let sound = self.scene.lent(sound, Kind::Sound)?;
                    let [delay] = finite([f32::from_bits(delay)])?;
                    let tag = self.sounds.play(sound as u16, delay);
                    self.scene.lend(id, Kind::Playback, tag)?;
                }
                Call::SoundDrop => {
                    let [id] = take(&mut tape)?;
                    let sound = self.scene.take_back(id, Kind::Sound)?;
                    self.sounds.release(sound as u16);
                }
                Call::PlaybackSetLooping => {
                    let [id, is_looping] = take(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    self.sounds.set_looping(tag, is_looping != 0);
                }
                Call::PlaybackSetVolume => {
                    let [id, by @ ..] = take::<3>(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    let [volume, seconds] = finite(by.map(f32::from_bits))?;
                    self.sounds.set_volume(tag, volume, seconds);
                }
                Call::PlaybackSetSpeed => {
                    let [id, by @ ..] = take::<3>(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    let [speed, seconds] = finite(by.map(f32::from_bits))?;
                    self.sounds.set_speed(tag, speed, seconds);
                }
                Call::PlaybackPause => {
                    let [id] = take(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    self.sounds.set_paused(tag, true);
                }
                Call::PlaybackResume => {
                    let [id] = take(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    self.sounds.set_paused(tag, false);
                }
                Call::PlaybackStop => {
                    let [id, seconds] = take(&mut tape)?;
                    let tag = self.scene.lent(id, Kind::Playback)?;
                    let [seconds] = finite([f32::from_bits(seconds)])?;
                    self.sounds.stop(tag, seconds);
                }
                Call::PlaybackDrop => {
                    let [id] = take(&mut tape)?;
                    // It plays on.
                    self.scene.take_back(id, Kind::Playback)?;
                }
                Call::WorkerNew => {
                    let [id] = take(&mut tape)?;
                    self.given(id)?;
                    let worker = self.workers.start()?;
                    self.scene.lend(id, Kind::Worker, worker)?;
                }
                Call::WorkerPost => {
                    let [id, len] = take(&mut tape)?;
                    let message = take_bytes(&mut tape, len)?;
                    let worker = self.scene.lent(id, Kind::Worker)?;
                    self.workers.post(worker, message)?;
                }
                Call::WorkerDrop => {
                    let [id] = take(&mut tape)?;
                    let worker = self.scene.take_back(id, Kind::Worker)?;
                    self.workers.stop(worker);
                }
                Call::MaterialNew
                | Call::MaterialSetValues
                | Call::MaterialSetSurface
                | Call::MaterialSetBlend
                | Call::MaterialSetDepth
                | Call::SurfaceNew
                | Call::SurfaceShow
                | Call::SurfaceClear
                | Call::SurfaceSetPixels
                | Call::SurfaceFill
                | Call::SurfaceDraw
                | Call::ShaderDrop
                | Call::MaterialDrop
                | Call::MeshDrop
                | Call::SurfaceDrop => self.draw(call, &mut tape)?,
                Call::ShaderLoad | Call::MeshNew => return Err("a call that is not for the tape"),
                Call::NodeId
                | Call::Root
                | Call::NodeBounds
                | Call::NodeContains
                | Call::Pick
                | Call::TextLineCount
                | Call::TextMeasure
                | Call::PictureLoad
                | Call::PictureNaturalSize
                | Call::AnimationLoad
                | Call::AnimationFrame
                | Call::AnimationIsComplete
                | Call::DeviceEventAt
                | Call::DeviceViewport
                | Call::DeviceCanvasSize
                | Call::InputsFind
                | Call::InputsChanged
                | Call::InputsNumber
                | Call::InputsBoolean
                | Call::InputsColor
                | Call::InputsChoice
                | Call::InputsText
                | Call::InputsNumbers
                | Call::InputsFired
                | Call::JobsRun
                | Call::SoundLoad
                | Call::SoundFromSamples
                | Call::SoundSeconds
                | Call::PlaybackPosition
                | Call::WorkerPoll
                | Call::WorkersAnswer
                | Call::SystemLog
                | Call::SystemNow
                | Call::SystemSeed
                | Call::SystemHas
                | Call::TextMetrics
                | Call::AnimationMarker
                | Call::SlotsFind
                | Call::SlotsSetImage => return Err("a call that is not for the tape"),
            }
        }

        Ok(None)
    }

    pub(crate) fn flush_gpu(&mut self) -> bool {
        let Self { gpu, scene, .. } = self;
        let is_drawn = gpu.flush(scene);
        for line in gpu.said() {
            self.log.add(line.as_bytes());
        }

        is_drawn
    }

    /// Does a call of `gpu`. There are few of them in a frame, so it is not in the loop.
    #[inline(never)]
    fn draw(&mut self, call: Call, tape: &mut &[u8]) -> Result<(), Refused> {
        let Self { gpu, scene, .. } = self;
        match call {
            Call::MaterialNew => {
                let [shader, id] = take(tape)?;
                let shader = scene.lent(shader, Kind::Shader)?;
                let material = gpu.new_material(shader)?;
                self.given(id)?;
                self.scene.lend(id, Kind::Material, material)?;
            }
            Call::MaterialSetValues => {
                let [id, len] = take(tape)?;
                let values = take_words(tape, len)?;
                gpu.set_values(scene.lent(id, Kind::Material)?, values)?;
            }
            Call::MaterialSetSurface => {
                let [id, slot, from] = take(tape)?;
                let from = scene.lent(from, Kind::Surface)?;
                gpu.set_surface(scene.lent(id, Kind::Material)?, slot, from)?;
            }
            Call::MaterialSetBlend => {
                let [id, blend] = take(tape)?;
                gpu.set_blend(scene.lent(id, Kind::Material)?, blend)?;
            }
            Call::MaterialSetDepth => {
                let [id, is_on] = take(tape)?;
                gpu.set_depth(scene.lent(id, Kind::Material)?, is_on != 0)?;
            }
            Call::SurfaceNew => {
                let [w, h, format, id] = take(tape)?;
                let surface = gpu.new_surface([w, h], format)?;
                self.given(id)?;
                self.scene.lend(id, Kind::Surface, surface)?;
            }
            Call::SurfaceShow => {
                let [id, node] = take(tape)?;
                scene.check_picture(node)?;
                gpu.show(scene.lent(id, Kind::Surface)?, node, scene)?;
            }
            Call::SurfaceClear => {
                let [id, color] = take(tape)?;
                let surface = scene.lent(id, Kind::Surface)?;
                scene.spend(gpu.work(surface, None, None))?;
                gpu.clear(surface, color)?;
            }
            Call::SurfaceSetPixels => {
                let [id, len] = take(tape)?;
                let pixels = take_bytes(tape, len)?;
                let surface = scene.lent(id, Kind::Surface)?;
                scene.spend(gpu.pixels(surface))?;
                gpu.set_pixels(surface, pixels)?;
            }
            Call::SurfaceFill => {
                let [id, material] = take(tape)?;
                let material = scene.lent(material, Kind::Material)?;
                let surface = scene.lent(id, Kind::Surface)?;
                scene.spend(gpu.work(surface, Some(material), None))?;
                gpu.draw(surface, material, None)?;
            }
            Call::SurfaceDraw => {
                let [id, mesh, material, copies] = take(tape)?;
                let mesh = Some((scene.lent(mesh, Kind::Mesh)?, copies));
                let material = scene.lent(material, Kind::Material)?;
                let surface = scene.lent(id, Kind::Surface)?;
                scene.spend(gpu.work(surface, Some(material), mesh))?;
                gpu.draw(surface, material, mesh)?;
            }
            Call::ShaderDrop => {
                let [id] = take(tape)?;
                gpu.drop_shader(scene.take_back(id, Kind::Shader)?);
            }
            Call::MaterialDrop => {
                let [id] = take(tape)?;
                gpu.drop_material(scene.take_back(id, Kind::Material)?);
            }
            Call::MeshDrop => {
                let [id] = take(tape)?;
                gpu.drop_mesh(scene.take_back(id, Kind::Mesh)?);
            }
            _ => {
                let [id] = take(tape)?;
                gpu.drop_surface(scene.take_back(id, Kind::Surface)?);
            }
        }

        Ok(())
    }

    /// Reads a call that is not to be done from the tape: the rest of it. Marked so as to
    /// be kept out of the loop that does the others.
    #[cold]
    fn read_far(&mut self, index: u32, rest: &[u8]) -> Result<Far, Refused> {
        let mut args = [0; 8];
        if rest.len() > size_of_val(&args) {
            return Err("a call after one that was to be done at once");
        }
        for (arg, word) in args.iter_mut().zip(rest.as_chunks().0) {
            *arg = u32::from_le_bytes(*word);
        }
        if index == STOP {
            self.missed = args[0].checked_sub(MISSING);
            return Err(self.missed.map_or(OTHER_KIND, |_| NOT_THERE));
        }
        let call = index.checked_sub(FAR).and_then(Call::of);

        Ok(Far {
            call: call.ok_or("a call there is not")?,
            args,
        })
    }

    /// The bytes that go where the script made room for them.
    pub(crate) fn copied(&self, of: &Copied) -> Result<&[u8], Refused> {
        let inputs = self.inputs.as_ref().ok_or(NO_INPUTS)?;

        inputs.bytes(of.input, of.of, of.count)
    }

    /// Refuses an id other than the one the script was to take.
    fn given(&mut self, id: u32) -> Result<(), Refused> {
        if self.ids.pop() == Some(id) {
            Ok(())
        } else {
            Err("an id that was not given")
        }
    }

    /// Does a call whose lists are in the script's memory, or that asks for
    /// something.
    pub(crate) fn far(&mut self, far: &Far, memory: &impl Memory) -> Result<Answer, Refused> {
        let [a, b, c, d, e, ..] = far.args;
        let [first, second] = &mut self.scratch;
        let bytes = |words: u32| words.checked_mul(4).ok_or(OUTSIDE);
        let mut answer = Answer::default();
        match far.call {
            Call::NodeBounds => {
                let bounds = self.scene.bounds(a)?;
                // An `option` is whether there is any, and then what.
                let [x, y, w, h] = bounds.unwrap_or_default().map(f32::to_bits);
                answer.words = Some([bounds.is_some().into(), x, y, w, h]);
            }
            Call::NodeContains => {
                let at = [b, c].map(f32::from_bits);
                answer.number = self.scene.contains(a, at)?.into();
            }
            Call::Pick => {
                let found = self.scene.pick([a, b].map(f32::from_bits))?;
                answer.words = Some([found.is_some().into(), found.unwrap_or_default(), 0, 0, 0]);
            }
            Call::ShapeSetPath => {
                let verbs = memory.read(b, c, first).ok_or(OUTSIDE)?;
                let points = memory.read(d, bytes(e)?, second).ok_or(OUTSIDE)?;
                self.scene.set_path(a, verbs, floats(points)?)?;
            }
            Call::ShapeSetDash => {
                let pattern = memory.read(b, bytes(c)?, first).ok_or(OUTSIDE)?;
                self.scene
                    .set_dash(a, floats(pattern)?, f32::from_bits(d))?;
            }
            Call::GradientSetStops => {
                let len = c.checked_mul(8).ok_or(OUTSIDE)?;
                let pairs = memory.read(b, len, first).ok_or(OUTSIDE)?;
                self.scene.set_stops(a, stops(pairs))?;
            }
            Call::TextSetText => {
                let text = memory.read(b, c, first).ok_or(OUTSIDE)?;
                self.scene.set_text(a, text)?;
            }
            Call::TextSetFont => {
                let name = memory.read(b, named(c)?, first).ok_or(OUTSIDE)?;
                self.scene.set_font(a, name, f32::from_bits(d))?;
            }
            Call::TextLineCount => answer.number = self.scene.line_count(a)?,
            Call::TextMeasure => answer.words = Some(sized(self.scene.measure(a)?)),
            Call::TextMetrics => {
                let [ascent, descent, height] = self.scene.metrics(a)?.map(f32::to_bits);
                answer.words = Some([ascent, descent, height, 0, 0]);
            }
            Call::PictureLoad => {
                let name = memory.read(b, named(c)?, first).ok_or(OUTSIDE)?;
                answer.number = self.scene.load_picture(a, name)?.into();
            }
            Call::PictureSetPixels => {
                let pixels = memory.read(d, e, first).ok_or(OUTSIDE)?;
                self.scene.set_pixels(a, [b, c], pixels)?;
            }
            Call::PictureNaturalSize => {
                let size = self.scene.natural_size(a)?;
                let [w, h] = size.unwrap_or_default().map(f32::to_bits);
                answer.words = Some([size.is_some().into(), w, h, 0, 0]);
            }
            Call::AnimationLoad => {
                let name = memory.read(b, named(c)?, first).ok_or(OUTSIDE)?;
                let info = self.scene.load_animation(a, name)?;
                let is_some = info.is_some().into();
                let info = info.unwrap_or_default();
                let [frames, seconds] = [info.frames, info.seconds].map(f32::to_bits);
                let [w, h] = info.size.map(f32::to_bits);
                answer.words = Some([is_some, frames, seconds, w, h]);
            }
            Call::AnimationMarker => {
                let name = memory.read(b, named(c)?, first).ok_or(OUTSIDE)?;
                let ends = self.scene.marker(a, name)?;
                let [begin, end] = ends.unwrap_or_default().map(f32::to_bits);
                answer.words = Some([ends.is_some().into(), begin, end, 0, 0]);
            }
            Call::SlotsFind => {
                let id = memory.read(b, named(c)?, first).ok_or(OUTSIDE)?;
                let slot = self.scene.find_slot(a, id, d)?;
                answer.words = Some([slot.is_some().into(), slot.unwrap_or_default(), 0, 0, 0]);
            }
            Call::SlotsSetText => {
                let text = memory.read(c, d, first).ok_or(OUTSIDE)?;
                self.scene.set_slot_text(a, b, text)?;
            }
            Call::SlotsSetImage => {
                let name = memory.read(c, named(d)?, first).ok_or(OUTSIDE)?;
                answer.number = self.scene.set_slot_image(a, b, name)?.into();
            }
            Call::InputsFind => {
                let id = memory.read(a, named(b)?, first).ok_or(OUTSIDE)?;
                let input = self.inputs.as_ref().and_then(|inputs| inputs.find(id, c));
                let is_some = input.is_some().into();
                answer.words = Some([is_some, input.unwrap_or_default(), 0, 0, 0]);
            }
            Call::InputsText | Call::InputsNumbers => {
                let is_text = far.call == Call::InputsText;
                answer.copy = Some(Copied {
                    input: a,
                    of: if is_text { Of::Text } else { Of::Numbers },
                    count: c,
                    at: b,
                });
            }
            Call::InputsSetText => {
                let text = memory.read(b, c, first).ok_or(OUTSIDE)?;
                set_text(lent(&mut self.inputs)?, a, text)?;
            }
            Call::InputsSetNumbers => {
                let numbers = memory.read(b, bytes(c)?, first).ok_or(OUTSIDE)?;
                let numbers = InputValue::Numbers(floats(numbers)?);
                lent(&mut self.inputs)?.set_by_script(a, numbers)?;
            }
            Call::JobsRun if a > MAX_JOBS => return Err("more than 65,535 jobs"),
            Call::JobsRun => answer.jobs = a,
            Call::SoundLoad => {
                let name = memory.read(a, named(b)?, first).ok_or(OUTSIDE)?;
                let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
                let sound = self.sounds.load(name, |steps| self.scene.spend(steps))?;
                let id = sound.map(|sound| self.scene.lend_next(Kind::Sound, sound.into()));
                let id = id.transpose()?;
                answer.words = Some([id.is_some().into(), id.unwrap_or_default(), 0, 0, 0]);
            }
            Call::SoundFromSamples => {
                self.scene.spend(d as usize)?;
                let samples = memory.read(c, bytes(d)?, first).ok_or(OUTSIDE)?;
                let sound = self.sounds.make(a, b != 0, floats(samples)?)?;
                answer.number = self.scene.lend_next(Kind::Sound, sound.into())?;
            }
            Call::SoundSeconds => {
                let sound = self.scene.lent(a, Kind::Sound)?;
                answer.number = self.sounds.seconds(sound as u16).to_bits();
            }
            Call::PlaybackPosition => {
                let tag = self.scene.lent(a, Kind::Playback)?;
                let position = self.sounds.position(tag);
                let is_some = position.is_some().into();
                answer.words = Some([is_some, position.unwrap_or_default().to_bits(), 0, 0, 0]);
            }
            Call::WorkerPost => {
                let message = memory.read(b, c, first).ok_or(OUTSIDE)?;
                let worker = self.scene.lent(a, Kind::Worker)?;
                self.workers.post(worker, message)?;
            }
            Call::WorkerPoll => {
                let worker = self.scene.lent(a, Kind::Worker)?;
                if b == u32::MAX {
                    let len = self.workers.next_len(worker)?;
                    answer.number = len.map_or(0, |len| len + 1);
                } else {
                    let (at, len) = (b, c);
                    answer.message = Some(Taken { worker, len, at });
                }
            }
            Call::WorkersAnswer => return Err("an answer, and is no worker"),
            Call::SystemLog => {
                let line = memory.read(a, Log::needs(b), first).ok_or(OUTSIDE)?;
                self.log.add(line);
            }
            Call::SystemNow => {
                let now = system::now();
                let (fraction, offset) = (now.fraction.to_bits(), now.offset as u32);
                answer.words = Some([now.seconds, fraction, offset, 0, 0]);
            }
            Call::SystemSeed => answer.number = self.seed,
            Call::SystemHas => {
                let name = memory.read(a, named(b)?, first).ok_or(OUTSIDE)?;
                answer.number = contract::has(name).into();
            }
            Call::ShaderLoad => {
                let name = memory.read(a, named(b)?, first).ok_or(OUTSIDE)?;
                let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
                let code = self.scene.shader(name);
                let shader = code.and_then(|code| self.gpu.load_shader(name, &code));
                let id = shader.map(|shader| self.scene.lend_next(Kind::Shader, shader));
                let id = id.transpose()?;
                answer.words = Some([id.is_some().into(), id.unwrap_or_default(), 0, 0, 0]);
            }
            Call::MaterialSetValues => {
                let values = memory.read(b, bytes(c)?, first).ok_or(OUTSIDE)?;
                let material = self.scene.lent(a, Kind::Material)?;
                self.gpu.set_values(material, values)?;
            }
            Call::SurfaceSetPixels => {
                let pixels = memory.read(b, c, first).ok_or(OUTSIDE)?;
                let surface = self.scene.lent(a, Kind::Surface)?;
                self.scene.spend(self.gpu.pixels(surface))?;
                self.gpu.set_pixels(surface, pixels)?;
            }
            Call::MeshNew => {
                let mut third = Vec::new();
                let layout = memory.read(a, b, first).ok_or(OUTSIDE)?;
                let corners = memory.read(c, bytes(d)?, second).ok_or(OUTSIDE)?;
                let len = bytes(far.args[5])?;
                let indices = memory.read(e, len, &mut third).ok_or(OUTSIDE)?;
                self.scene.spend((corners.len() + indices.len()) / 4)?;
                let mesh = self.gpu.new_mesh(layout, corners, indices)?;
                answer.number = self.scene.lend_next(Kind::Mesh, mesh)?;
            }
            Call::AnimationFrame => answer.number = self.scene.frame(a)?.to_bits(),
            Call::AnimationIsComplete => answer.number = self.scene.is_complete(a)?.into(),
            _ => return Err("a call that is for the tape"),
        }

        Ok(answer)
    }

    /// The ids to post in the mailbox, when it is short of them. There is at
    /// least one: the script takes one without asking whether there is any.
    pub(crate) fn ids(&mut self) -> Result<Option<&[u32]>, Refused> {
        const FULL: usize = MAX_IDS as usize;

        if self.ids.len() > FULL / 2 {
            return Ok(None);
        }
        while self.ids.len() < FULL {
            let Some(id) = self.scene.reserve() else {
                break;
            };
            self.ids.push(id);
        }

        if self.ids.is_empty() {
            return Err(TOO_MANY);
        }

        Ok(Some(&self.ids))
    }
}

/// Has every call end in a flush, which a job may not do: the tape is full and there
/// are no ids. Answers what [`open`] is to put back.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn close(memory: &mut [u8]) -> [u8; 4] {
    let (end, ids) = (TAPE_END as usize, IDS_LEN as usize);
    memory[end..end + 4].fill(0xFF);
    let left = memory[ids..ids + 4].try_into().unwrap_or_default();
    memory[ids..ids + 4].fill(0);

    left
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open(memory: &mut [u8], left: [u8; 4]) {
    let (end, ids) = (TAPE_END as usize, IDS_LEN as usize);
    memory[end..end + 4].fill(0);
    memory[ids..ids + 4].copy_from_slice(&left);
}

/// Puts what the script is told in its mailbox: `memory` is all of its memory.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn tell(memory: &mut [u8], at: u32, words: &[u32]) -> Result<(), Refused> {
    let slots = memory
        .get_mut(at as usize..mailbox::SIZE as usize)
        .ok_or(OUTSIDE)?;
    for (slot, word) in slots.as_chunks_mut().0.iter_mut().zip(words) {
        *slot = word.to_le_bytes();
    }

    Ok(())
}

/// The number of an [`Answer`] and its jobs: small enough that the loop of
/// [`Host::replay`] does not hold on to where it goes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Drained {
    pub(crate) number: u32,
    pub(crate) jobs: u32,
}

/// Does what is in a script's mailbox: `memory` is all of its memory. Answers the last
/// call.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn drain(host: &mut Host, memory: &mut [u8]) -> Result<Drained, Refused> {
    struct Own<'m>(&'m [u8]);

    impl Memory for Own<'_> {
        fn read<'a>(&'a self, at: u32, len: u32, _: &'a mut Vec<u32>) -> Option<&'a [u8]> {
            self.0.get(at as usize..)?.get(..len as usize)
        }
    }

    let (mailbox, own) = memory
        .split_at_mut_checked(mailbox::SIZE as usize)
        .ok_or(OUTSIDE)?;
    let (tape, ids) = {
        let (head, tape) = mailbox.split_at_mut(mailbox::TAPE as usize);
        (tape, head)
    };
    let word = |at: u32| at as usize..at as usize + 4;
    let end = &mut ids[word(mailbox::TAPE_END)];
    let len = u32::from_le_bytes([end[0], end[1], end[2], end[3]]).min(TAPE_LEN);
    end.fill(0);

    let answer = match host.replay(&tape[..len as usize])? {
        Some(far) => host.far(&far, &Own(own))?,
        None => Answer::default(),
    };
    if let Some(copy) = &answer.copy {
        let bytes = host.copied(copy)?;
        own.get_mut(copy.at as usize..)
            .and_then(|own| own.get_mut(..bytes.len()))
            .ok_or(OUTSIDE)?
            .copy_from_slice(bytes);
    }
    if let Some(Taken { worker, len, at }) = answer.message {
        let message = host.workers.take(worker)?;
        own.get_mut(at as usize..)
            .and_then(|own| own.get_mut(..len as usize))
            .filter(|room| room.len() == message.len())
            .ok_or(OUTSIDE)?
            .copy_from_slice(&message);
    }
    if let Some(words) = answer.words {
        let slots = ids[ANSWER as usize..].as_chunks_mut::<4>().0.iter_mut();
        for (slot, number) in slots.zip(words) {
            *slot = number.to_le_bytes();
        }
    }
    if let Some(fresh) = host.ids()? {
        ids[word(IDS_LEN)].copy_from_slice(&(fresh.len() as u32).to_le_bytes());
        let slots = ids[IDS as usize..].as_chunks_mut::<4>().0.iter_mut();
        for (slot, id) in slots.zip(fresh) {
            *slot = id.to_le_bytes();
        }
    }
    Ok(Drained {
        number: answer.number,
        jobs: answer.jobs,
    })
}
