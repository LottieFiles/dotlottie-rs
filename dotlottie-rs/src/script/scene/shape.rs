use std::{ptr, slice};

use super::{are_within, channels, done, finite, sizes, tvg};
use super::{Kind, Node, Refused, Scene};
use super::{
    BOXED, DASHED, EVEN_ODD, FILLED, OPEN, STROKED, STROKE_FIRST, TRIMMED_AS_ONE, UNMEASURED,
};
use super::{MAX_SIZE, NOT_FINITE, NO_NODE, NO_SUCH, SLOT_MASK, TOO_LARGE};

const MAX_DASHES: f64 = 65_536.0;
const NARROW: f32 = 16.0;
const LEAST_DASHES: f64 = 0.001;

const RECT_POINTS: usize = 17;
const ELLIPSE_POINTS: usize = 13;

const NO_START: Refused = "a part of a path that does not start with a move";

#[derive(Clone, Copy)]
pub(super) struct Look {
    fill: u32,
    stroke: u32,
    pub(super) width: f32,
    pub(super) color: u32,
    pub(super) miter_limit: f32,
    pub(super) cap: u8,
    pub(super) join: u8,
    trim: [f32; 2],
}

impl Look {
    pub(super) const START: Self = Self {
        fill: 0,
        stroke: 0,
        width: 0.0,
        color: 0,
        miter_limit: 4.0,
        cap: tvg::Tvg_Stroke_Cap_TVG_STROKE_CAP_SQUARE as u8,
        join: tvg::Tvg_Stroke_Join_TVG_STROKE_JOIN_BEVEL as u8,
        trim: [0.0, 1.0],
    };
}

fn are_sizes(points: &[[f32; 2]]) -> bool {
    const SIGNS: u64 = 1 << 63 | 1 << 31;
    const LEFT: u64 = (i32::MAX as u32 - MAX_SIZE.to_bits()) as u64;

    let past = points.iter().fold(0, |past, [x, y]| {
        let both = u64::from(y.to_bits()) << 32 | u64::from(x.to_bits());
        past | ((both & !SIGNS) + (LEFT << 32 | LEFT))
    });

    past & SIGNS == 0
}

fn start_of<T>(list: &[T]) -> *const T {
    if list.is_empty() {
        ptr::null()
    } else {
        list.as_ptr()
    }
}

impl Scene {
    #[inline(always)]
    fn shape(&mut self, id: u32) -> Result<(usize, &mut Node), Refused> {
        let slot = (id & SLOT_MASK) as usize;
        match self.nodes.get_mut(slot) {
            Some(node) if node.id == id && node.kind == Kind::Shape => Ok((slot, node)),
            Some(node) if node.id == id && !node.paint.is_null() => {
                Err("a node that is not a shape")
            }
            _ => Err(NO_NODE),
        }
    }

    #[inline(always)]
    fn path(
        &mut self,
        id: u32,
        is_open: bool,
        points: usize,
        is_more: bool,
    ) -> Result<tvg::Tvg_Paint, Refused> {
        let (slot, _) = self.shape(id)?;

        self.path_at(slot, is_open, points, is_more)
    }

    #[inline(always)]
    fn open_path(
        &mut self,
        id: u32,
        is_open: bool,
        points: usize,
    ) -> Result<tvg::Tvg_Paint, Refused> {
        let (slot, node) = self.shape(id)?;
        if node.flags & OPEN == 0 {
            return Err(NO_START);
        }

        self.path_at(slot, is_open, points, true)
    }

    #[inline(always)]
    fn path_at(
        &mut self,
        slot: usize,
        is_open: bool,
        points: usize,
        is_more: bool,
    ) -> Result<tvg::Tvg_Paint, Refused> {
        self.lengthen(slot, points, is_more)?;
        let node = &mut self.nodes[slot];
        let paint = node.paint;
        node.flags = node.flags & !(OPEN | BOXED) | if is_open { OPEN } else { 0 };
        if node.flags & DASHED != 0 {
            self.measure_later(slot);
        }
        self.is_changed = true;

        Ok(paint)
    }

    #[cold]
    pub(super) fn measure_later(&mut self, slot: usize) {
        let node = &mut self.nodes[slot];
        if node.flags & UNMEASURED == 0 {
            node.flags |= UNMEASURED;
            self.dashed.push(slot as u32);
        }
    }

    pub(crate) fn clear_path(&mut self, id: u32) -> Result<(), Refused> {
        let paint = self.path(id, false, 0, false)?;
        done(unsafe { tvg::tvg_shape_reset(paint) }, "a path not cleared")
    }

    pub(crate) fn move_to(&mut self, id: u32, to: [f32; 2]) -> Result<(), Refused> {
        let [x, y] = sizes(to)?;
        let paint = self.path(id, true, 1, true)?;
        done(
            unsafe { tvg::tvg_shape_move_to(paint, x, y) },
            "a move not added",
        )
    }

    pub(crate) fn line_to(&mut self, id: u32, to: [f32; 2]) -> Result<(), Refused> {
        let [x, y] = sizes(to)?;
        let paint = self.open_path(id, true, 1)?;
        done(
            unsafe { tvg::tvg_shape_line_to(paint, x, y) },
            "a line not added",
        )
    }

    pub(crate) fn cubic_to(&mut self, id: u32, points: [f32; 6]) -> Result<(), Refused> {
        let [x1, y1, x2, y2, x, y] = sizes(points)?;
        let paint = self.open_path(id, true, 3)?;
        let added = unsafe { tvg::tvg_shape_cubic_to(paint, x1, y1, x2, y2, x, y) };
        done(added, "a cubic not added")
    }

    pub(crate) fn close(&mut self, id: u32) -> Result<(), Refused> {
        let paint = self.open_path(id, false, 0)?;
        done(unsafe { tvg::tvg_shape_close(paint) }, "a path not closed")
    }

    pub(crate) fn rect(&mut self, id: u32, rect: [f32; 5]) -> Result<(), Refused> {
        let [x, y, w, h, radius] = sizes(rect)?;
        let paint = self.path(id, false, RECT_POINTS, true)?;
        let added = unsafe { tvg::tvg_shape_append_rect(paint, x, y, w, h, radius, radius, true) };
        done(added, "a rectangle not added")
    }

    pub(crate) fn ellipse(&mut self, id: u32, ellipse: [f32; 4]) -> Result<(), Refused> {
        let [cx, cy, rx, ry] = sizes(ellipse)?;
        let paint = self.path(id, false, ELLIPSE_POINTS, true)?;
        let added = unsafe { tvg::tvg_shape_append_circle(paint, cx, cy, rx, ry, true) };
        done(added, "an ellipse not added")
    }

    pub(crate) fn set_path(
        &mut self,
        id: u32,
        verbs: &[u8],
        points: &[f32],
    ) -> Result<(), Refused> {
        const {
            assert!(tvg::TVG_PATH_COMMAND_CLOSE == 0);
            assert!(tvg::TVG_PATH_COMMAND_MOVE_TO == 1);
            assert!(tvg::TVG_PATH_COMMAND_LINE_TO == 2);
            assert!(tvg::TVG_PATH_COMMAND_CUBIC_TO == 3);
        }
        const BROKEN: u8 = 1 << 7;
        const TAKES: [[u8; 4]; 2] = [[BROKEN, 1, BROKEN, BROKEN], [0, 1, 1, 3]];

        let (mut takes, mut all, mut is_open) = (0, 0, false);
        for &verb in verbs {
            let of_verb = TAKES[usize::from(is_open)].get(usize::from(verb));
            let points = *of_verb.ok_or("a verb there is not")?;
            takes += usize::from(points);
            all |= points;
            is_open = verb != 0;
        }
        if all & BROKEN != 0 {
            return Err(NO_START);
        }
        if 2 * takes != points.len() {
            return Err("a path of more or fewer points than its verbs take");
        }
        if !are_sizes(points.as_chunks().0) {
            return Err(TOO_LARGE);
        }
        let paint = self.path(id, is_open, takes, false)?;
        unsafe {
            done(tvg::tvg_shape_reset(paint), "a path not cleared")?;
            if verbs.is_empty() {
                return Ok(());
            }
            let added = tvg::tvg_shape_append_path(
                paint,
                verbs.as_ptr(),
                verbs.len() as u32,
                points.as_ptr().cast(),
                takes as u32,
            );
            done(added, "a path not set")
        }
    }

    pub(crate) fn fill(&mut self, id: u32, color: u32) -> Result<(), Refused> {
        let (_, node) = self.shape(id)?;
        if node.color == color && node.flags & FILLED == 0 {
            return Ok(());
        }
        node.color = color;
        node.flags &= !FILLED;
        let [r, g, b, a] = channels(color);
        let filled = unsafe { tvg::tvg_shape_set_fill_color(node.paint, r, g, b, a) };
        self.is_changed = true;
        done(filled, "a colour not set")
    }

    pub(crate) fn fill_gradient(&mut self, id: u32, gradient: u32) -> Result<(), Refused> {
        let index = self.gradient(gradient)?;
        let (slot, _) = self.shape(id)?;
        let gradient = &self.gradients[index];
        let (node, look) = (&mut self.nodes[slot], &mut self.looks[slot]);
        if node.flags & FILLED != 0 && look.fill == gradient.stamp {
            return Ok(());
        }
        let mut now = ptr::null_mut();
        unsafe {
            if node.flags & FILLED != 0 {
                tvg::tvg_shape_get_gradient(node.paint, &mut now);
            }
            let set = tvg::tvg_shape_set_gradient(node.paint, gradient.set_on(now)?);
            done(set, "a gradient not set")?;
        }
        node.flags |= FILLED;
        look.fill = gradient.stamp;
        self.is_changed = true;

        Ok(())
    }

    pub(crate) fn set_fill_rule(&mut self, id: u32, rule: u32) -> Result<(), Refused> {
        const {
            assert!(tvg::Tvg_Fill_Rule_TVG_FILL_RULE_NON_ZERO == 0);
            assert!(tvg::Tvg_Fill_Rule_TVG_FILL_RULE_EVEN_ODD == 1);
        }

        if rule > 1 {
            return Err(NO_SUCH);
        }
        let (slot, node) = self.shape(id)?;
        if (node.flags & EVEN_ODD != 0) == (rule == 1) {
            return Ok(());
        }
        node.flags ^= EVEN_ODD;
        let set = unsafe { tvg::tvg_shape_set_fill_rule(node.paint, rule as tvg::Tvg_Fill_Rule) };
        self.move_anew(slot);
        done(set, "a fill rule not set")
    }

    #[inline(always)]
    fn set_stroke_width(&mut self, slot: usize, width: f32) -> Result<(), Refused> {
        if self.looks[slot].width == width {
            return Ok(());
        }
        self.looks[slot].width = width;
        self.nodes[slot].flags &= !BOXED;
        self.is_changed = true;
        if self.nodes[slot].flags & DASHED != 0 {
            self.measure_later(slot);
        }
        let set = unsafe { tvg::tvg_shape_set_stroke_width(self.nodes[slot].paint, width) };
        done(set, "a stroke not set")
    }

    pub(crate) fn stroke(&mut self, id: u32, width: f32, color: u32) -> Result<(), Refused> {
        let [width] = sizes([width])?;
        let (slot, _) = self.shape(id)?;
        self.set_stroke_width(slot, width.max(0.0))?;
        let (node, look) = (&mut self.nodes[slot], &mut self.looks[slot]);
        if look.color == color && node.flags & STROKED == 0 {
            return Ok(());
        }
        look.color = color;
        node.flags &= !STROKED;
        self.is_changed = true;
        let [r, g, b, a] = channels(color);
        let set = unsafe { tvg::tvg_shape_set_stroke_color(node.paint, r, g, b, a) };
        done(set, "a stroke not set")
    }

    pub(crate) fn stroke_gradient(
        &mut self,
        id: u32,
        width: f32,
        gradient: u32,
    ) -> Result<(), Refused> {
        let [width] = sizes([width])?;
        let index = self.gradient(gradient)?;
        let (slot, _) = self.shape(id)?;
        self.set_stroke_width(slot, width.max(0.0))?;
        let gradient = &self.gradients[index];
        let (node, look) = (&mut self.nodes[slot], &mut self.looks[slot]);
        if node.flags & STROKED != 0 && look.stroke == gradient.stamp {
            return Ok(());
        }
        let mut now = ptr::null_mut();
        unsafe {
            if node.flags & STROKED != 0 {
                tvg::tvg_shape_get_stroke_gradient(node.paint, &mut now);
            }
            let set = tvg::tvg_shape_set_stroke_gradient(node.paint, gradient.set_on(now)?);
            done(set, "a gradient not set")?;
        }
        node.flags |= STROKED;
        look.stroke = gradient.stamp;
        self.is_changed = true;

        Ok(())
    }

    pub(crate) fn set_stroke_style(
        &mut self,
        id: u32,
        [cap, join]: [u32; 2],
        miter_limit: f32,
    ) -> Result<(), Refused> {
        const {
            assert!(tvg::Tvg_Stroke_Cap_TVG_STROKE_CAP_BUTT == 0);
            assert!(tvg::Tvg_Stroke_Cap_TVG_STROKE_CAP_ROUND == 1);
            assert!(tvg::Tvg_Stroke_Cap_TVG_STROKE_CAP_SQUARE == 2);
            assert!(tvg::Tvg_Stroke_Join_TVG_STROKE_JOIN_MITER == 0);
            assert!(tvg::Tvg_Stroke_Join_TVG_STROKE_JOIN_ROUND == 1);
            assert!(tvg::Tvg_Stroke_Join_TVG_STROKE_JOIN_BEVEL == 2);
        }
        const WHY: Refused = "a stroke's style not set";
        const MOST: f32 = 1000.0;

        if cap > 2 || join > 2 {
            return Err(NO_SUCH);
        }
        let [limit] = finite([miter_limit])?.map(|limit| limit.clamp(0.0, MOST));
        let (slot, node) = self.shape(id)?;
        let (paint, look) = (node.paint, &mut self.looks[slot]);
        unsafe {
            if u32::from(look.cap) != cap {
                look.cap = cap as u8;
                self.is_changed = true;
                done(tvg::tvg_shape_set_stroke_cap(paint, cap as _), WHY)?;
            }
            if u32::from(look.join) != join {
                look.join = join as u8;
                self.is_changed = true;
                done(tvg::tvg_shape_set_stroke_join(paint, join as _), WHY)?;
            }
            if look.miter_limit != limit {
                look.miter_limit = limit;
                self.is_changed = true;
                done(tvg::tvg_shape_set_stroke_miterlimit(paint, limit), WHY)?;
            }
        }

        Ok(())
    }

    pub(crate) fn set_stroke_first(&mut self, id: u32, is_first: bool) -> Result<(), Refused> {
        let (_, node) = self.shape(id)?;
        if (node.flags & STROKE_FIRST != 0) == is_first {
            return Ok(());
        }
        node.flags ^= STROKE_FIRST;
        let set = unsafe { tvg::tvg_shape_set_paint_order(node.paint, is_first) };
        self.is_changed = true;
        done(set, "a stroke's order not set")
    }

    pub(crate) fn set_dash(
        &mut self,
        id: u32,
        pattern: &[f32],
        offset: f32,
    ) -> Result<(), Refused> {
        finite([offset])?;
        if !are_within(pattern, f32::MAX) {
            return Err(NOT_FINITE);
        }
        let (slot, node) = self.shape(id)?;
        let paint = node.paint;
        let (mut now, mut count, mut from) = (ptr::null(), 0, 0.0);
        let is_same = unsafe {
            tvg::tvg_shape_get_stroke_dash(paint, &mut now, &mut count, &mut from);
            let is_same = count as usize == pattern.len()
                && (now.is_null() || slice::from_raw_parts(now, count as usize) == pattern);
            if is_same && (from == offset || pattern.is_empty()) {
                return Ok(());
            }
            self.lengthen_dashes(slot, pattern.len())?;
            let set = tvg::tvg_shape_set_stroke_dash(
                paint,
                start_of(pattern),
                pattern.len() as u32,
                offset,
            );
            done(set, "dashes not set")?;
            is_same
        };
        self.is_changed = true;
        if pattern.is_empty() {
            self.nodes[slot].flags &= !DASHED;
        } else {
            self.nodes[slot].flags |= DASHED;
            if !is_same {
                self.measure_later(slot);
            }
        }

        Ok(())
    }

    pub(super) fn count_dashes(&mut self) -> Result<(), Refused> {
        while let Some(slot) = self.dashed.pop() {
            let node = &mut self.nodes[slot as usize];
            if node.flags & UNMEASURED == 0 {
                continue;
            }
            node.flags &= !UNMEASURED;
            let times = f64::from(self.looks[slot as usize].width.max(NARROW) / NARROW);
            if unsafe { dashes(node.paint) } * times > MAX_DASHES {
                return Err("a stroke of more dashes than one so wide may have");
            }
        }

        Ok(())
    }

    pub(crate) fn set_trim(
        &mut self,
        id: u32,
        ends: [f32; 2],
        is_together: bool,
    ) -> Result<(), Refused> {
        let [begin, end] = finite(ends)?;
        let (slot, _) = self.shape(id)?;
        let len = (end - begin).abs();
        let trim = if len >= 1.0 {
            [0.0, 1.0]
        } else {
            let begin = begin.min(end).rem_euclid(1.0);
            [begin, begin + len]
        };
        let (node, look) = (&mut self.nodes[slot], &mut self.looks[slot]);
        if look.trim == trim && (node.flags & TRIMMED_AS_ONE == 0) == is_together {
            return Ok(());
        }
        look.trim = trim;
        if is_together {
            node.flags &= !TRIMMED_AS_ONE;
        } else {
            node.flags |= TRIMMED_AS_ONE;
        }
        self.is_changed = true;
        let [begin, end] = trim;
        let set = unsafe { tvg::tvg_shape_set_trimpath(node.paint, begin, end, is_together) };
        done(set, "a path not trimmed")
    }
}

unsafe fn dashes(paint: tvg::Tvg_Paint) -> f64 {
    let (mut pattern, mut count, mut offset) = (ptr::null(), 0, 0.0);
    let (mut verbs, mut verbs_len) = (ptr::null(), 0);
    let (mut points, mut points_len) = (ptr::null(), 0);
    let (pattern, verbs, points) = unsafe {
        tvg::tvg_shape_get_stroke_dash(paint, &mut pattern, &mut count, &mut offset);
        tvg::tvg_shape_get_path(
            paint,
            &mut verbs,
            &mut verbs_len,
            &mut points,
            &mut points_len,
        );
        if pattern.is_null() || verbs.is_null() || points.is_null() {
            return 0.0;
        }
        (
            slice::from_raw_parts(pattern, count as usize),
            slice::from_raw_parts(verbs, verbs_len as usize),
            slice::from_raw_parts(points, points_len as usize),
        )
    };
    let period: f64 = pattern.iter().copied().map(f64::from).sum();
    if period < LEAST_DASHES {
        return 0.0;
    }

    let mut points = points.iter().map(|at| [f64::from(at.x), f64::from(at.y)]);
    let (mut start, mut at, mut len) = ([0.0; 2], [0.0; 2], 0.0);
    let far = |from: [f64; 2], to: [f64; 2]| {
        let [x, y] = [to[0] - from[0], to[1] - from[1]];
        (x * x + y * y).sqrt()
    };
    for &verb in verbs {
        if verb == tvg::TVG_PATH_COMMAND_CLOSE as u8 {
            len += far(at, start);
            at = start;
        } else if verb == tvg::TVG_PATH_COMMAND_MOVE_TO as u8 {
            start = points.next().unwrap_or(start);
            at = start;
        } else {
            let takes = if verb == tvg::TVG_PATH_COMMAND_CUBIC_TO as u8 {
                3
            } else {
                1
            };
            for next in points.by_ref().take(takes) {
                len += far(at, next);
                at = next;
            }
        }
    }

    len / period * pattern.len() as f64
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{is_within, Along, Kind, Scene, ROOT, SLOT_MASK};
    use super::{are_sizes, tvg, MAX_SIZE};
    use crate::assets::Assets;
    use crate::{ColorSpace, Player};

    pub(in crate::script::scene) const SIDE: u32 = 60;

    pub(in crate::script::scene) struct Canvas(tvg::Tvg_Canvas, Vec<u32>);

    impl Canvas {
        fn of(scene: &Scene) -> Self {
            Self::zoomed(scene, 1)
        }

        pub(in crate::script::scene) fn zoomed(scene: &Scene, by: u32) -> Self {
            let side = SIDE * by;
            let mut pixels = vec![0_u32; (side * side) as usize];
            unsafe {
                let default = tvg::Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT;
                let abgr = tvg::Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
                let canvas = tvg::tvg_swcanvas_create(default);
                tvg::tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), side, side, side, abgr);
                tvg::tvg_paint_scale(scene.paint(), by as f32);
                tvg::tvg_canvas_add(canvas, scene.paint());
                Self(canvas, pixels)
            }
        }

        pub(in crate::script::scene) fn draw(&mut self, scene: &mut Scene) -> Vec<u32> {
            scene.flush().unwrap();
            unsafe {
                tvg::tvg_canvas_update(self.0);
                tvg::tvg_canvas_draw(self.0, true);
                tvg::tvg_canvas_sync(self.0);
            }
            self.1.clone()
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            unsafe { tvg::tvg_canvas_destroy(self.0) };
        }
    }

    fn dressed(scene: &mut Scene, has_gradient: bool) -> [u32; 2] {
        let id = scene.reserve().unwrap();
        scene.create(id, Kind::Shape).unwrap();
        scene.add(ROOT, id).unwrap();
        scene.move_to(id, [5.0, 5.0]).unwrap();
        for to in [[50.0, 15.0], [10.0, 30.0], [45.0, 50.0], [30.0, 5.0]] {
            scene.line_to(id, to).unwrap();
        }
        scene.set_position(id, [3.0, 4.0]).unwrap();
        scene.set_fill_rule(id, 1).unwrap();
        scene.set_stroke_style(id, [1, 1], 7.0).unwrap();
        scene.set_stroke_first(id, true).unwrap();
        scene.set_dash(id, &[9.0, 5.0], 2.0).unwrap();
        scene.set_trim(id, [0.1, 0.8], true).unwrap();
        let gradient = scene.reserve().unwrap();
        let line = Along::Line([0.0, 0.0, 50.0, 50.0]);
        scene.create_gradient(gradient, line).unwrap();
        let stops = [(0.0, 0xFF00_00FF), (1.0, 0x0000_FFFF)].into_iter();
        scene.set_stops(gradient, stops).unwrap();
        if has_gradient {
            scene.fill_gradient(id, gradient).unwrap();
            scene.stroke_gradient(id, 4.0, gradient).unwrap();
        } else {
            scene.fill(id, 0x00FF_00FF).unwrap();
            scene.stroke(id, 4.0, 0xFF00_00FF).unwrap();
        }
        [id, gradient]
    }

    #[test]
    fn a_shape_in_the_place_of_another_is_new() {
        let mut player = Player::new();
        let abgr = ColorSpace::ABGR8888;
        player.set_sw_target(SIDE, SIDE, abgr).unwrap();
        for has_gradient in [false, true] {
            let mut scene = Scene::new(Assets::default()).unwrap();
            dressed(&mut scene, has_gradient);
            let expected = Canvas::of(&scene).draw(&mut scene);
            assert!(expected.iter().any(|&pixel| pixel != 0));
            for before in [false, true] {
                let mut scene = Scene::new(Assets::default()).unwrap();
                let [first, gradient] = dressed(&mut scene, before);
                let mut canvas = Canvas::of(&scene);
                assert!(canvas.draw(&mut scene).iter().any(|&pixel| pixel != 0));
                scene.release_gradient(gradient).unwrap();
                scene.detach(first).unwrap();
                scene.release(first).unwrap();
                assert!(canvas.draw(&mut scene).iter().all(|&pixel| pixel == 0));
                let [second, _] = dressed(&mut scene, has_gradient);
                assert_eq!(second & SLOT_MASK, first & SLOT_MASK);
                assert_ne!(second, first);
                assert!(
                    canvas.draw(&mut scene) == expected,
                    "{before} {has_gradient}"
                );
            }
        }
    }

    #[test]
    fn a_node_in_the_place_of_another_is_new() {
        fn square(scene: &mut Scene) -> u32 {
            let id = scene.reserve().unwrap();
            scene.create(id, Kind::Shape).unwrap();
            scene.rect(id, [0.0, 0.0, 30.0, 20.0, 0.0]).unwrap();
            scene.fill(id, 0xFF00_00FF).unwrap();
            id
        }
        fn set(scene: &mut Scene, id: u32, is_masked: bool) {
            scene.set_position(id, [12.0, 9.0]).unwrap();
            scene.set_rotation(id, 0.4).unwrap();
            scene.set_scale(id, [1.2, 0.8]).unwrap();
            scene.set_pivot(id, [15.0, 10.0]).unwrap();
            scene.set_opacity(id, 0.6).unwrap();
            scene.set_blend(id, 2).unwrap();
            let cover = square(scene);
            scene.set_position(cover, [10.0, 8.0]).unwrap();
            if is_masked {
                scene.set_mask(id, Some(cover), 0).unwrap();
            } else {
                scene.set_clip(id, Some(cover)).unwrap();
            }
            scene.release(cover).unwrap();
        }

        let mut player = Player::new();
        let abgr = ColorSpace::ABGR8888;
        player.set_sw_target(SIDE, SIDE, abgr).unwrap();
        for (is_set, is_masked) in [(false, false), (true, false), (false, true), (true, true)] {
            let seen = |scene: &mut Scene, canvas: &mut Canvas| {
                let id = square(scene);
                scene.add(ROOT, id).unwrap();
                if is_set {
                    set(scene, id, is_masked);
                }
                let places = [[1.0, 1.0], [20.0, 15.0], [35.0, 20.0]];
                let is_at = places.map(|at| scene.contains(id, at).unwrap());
                let bounds = scene.bounds(id).unwrap();
                (id, canvas.draw(scene), is_at, bounds)
            };
            let mut scene = Scene::new(Assets::default()).unwrap();
            let mut canvas = Canvas::of(&scene);
            let expected = seen(&mut scene, &mut canvas);
            assert!(expected.1.iter().any(|&pixel| pixel != 0));

            let mut scene = Scene::new(Assets::default()).unwrap();
            let mut canvas = Canvas::of(&scene);
            let first = square(&mut scene);
            scene.add(ROOT, first).unwrap();
            set(&mut scene, first, !is_masked);
            canvas.draw(&mut scene);
            scene.bounds(first).unwrap();
            scene.set_visible(first, false).unwrap();
            scene.detach(first).unwrap();
            scene.release(first).unwrap();
            let other = square(&mut scene);
            assert_ne!(other & SLOT_MASK, first & SLOT_MASK);
            let second = seen(&mut scene, &mut canvas);
            assert_eq!(second.0 & SLOT_MASK, first & SLOT_MASK);
            assert_ne!(second.0, first);
            assert!(second.1 == expected.1, "{is_set}");
            assert_eq!((second.2, second.3), (expected.2, expected.3), "{is_set}");
        }
    }

    #[test]
    fn a_point_is_within_if_both_its_numbers_are() {
        let past = MAX_SIZE.next_up();
        let numbers = [0.0, 1.0, MAX_SIZE, past, 1e30, f32::MAX, f32::INFINITY];
        let signed = numbers.iter().flat_map(|&number| [number, -number]);
        let numbers: Vec<_> = signed
            .chain([f32::NAN, -f32::NAN, f32::MIN_POSITIVE])
            .collect();
        for &x in &numbers {
            for &y in &numbers {
                let is = [x, y].iter().all(|number| is_within(number, MAX_SIZE));
                assert_eq!(are_sizes(&[[x, y]]), is, "{x} {y}");
                assert_eq!(are_sizes(&[[1.0, 2.0], [x, y], [0.0, 0.0]]), is, "{x} {y}");
            }
        }
    }
}
