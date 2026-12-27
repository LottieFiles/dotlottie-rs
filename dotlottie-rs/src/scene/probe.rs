use std::ops::ControlFlow;
use std::{ptr, slice};

use super::{finite, tvg};
use super::{Kind, Look, Refused, Scene};
use super::{BOXED, CLIP, COVERED, EVEN_ODD, FILLED, FORMED, HELD, HIDDEN, MASK};
use super::{MAX_DEPTH, NONE, ROOT, STROKED, TOO_MUCH};

type Point = [f32; 2];
pub(super) type Extent = [f32; 4];

pub(super) const NOWHERE: Extent = [
    f32::INFINITY,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NEG_INFINITY,
];
const NEAR: f32 = 0.1;
const BUTT: u8 = 0;
const MITER: u8 = 0;
const ROUND: u8 = 1;
const MAX_LINES: f32 = 128.0;

#[derive(Clone, Copy)]
pub(super) struct Place(pub(super) [f32; 6]);

impl Place {
    const HERE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn of(self, [px, py]: Point) -> Point {
        let Self([a, b, c, d, x, y]) = self;
        [a * px + c * py + x, b * px + d * py + y]
    }

    fn after(self, Self([a, b, c, d, x, y]): Self) -> Self {
        let Self([e, f, g, h, ..]) = self;
        let [x, y] = self.of([x, y]);
        Self([
            e * a + g * b,
            f * a + h * b,
            e * c + g * d,
            f * c + h * d,
            x,
            y,
        ])
    }

    fn back(self) -> Option<Self> {
        let Self([a, b, c, d, x, y]) = self;
        let area = a * d - b * c;
        if area == 0.0 || !area.is_finite() {
            return None;
        }
        let [a, b, c, d] = [d / area, -b / area, -c / area, a / area];
        Some(Self([a, b, c, d, -(a * x + c * y), -(b * x + d * y)]))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Spot {
    at: Point,
    unit: f32,
}

impl Spot {
    fn into(self, place: Place) -> Option<Self> {
        let back = place.back()?;
        let Place([a, b, c, d, ..]) = back;
        Some(Self {
            at: back.of(self.at),
            unit: self.unit * (a * d - b * c).abs().sqrt(),
        })
    }
}

fn include(extent: &mut Extent, [x, y]: Point) {
    let [left, top, right, bottom] = *extent;
    *extent = [left.min(x), top.min(y), right.max(x), bottom.max(y)];
}

fn is_in([left, top, right, bottom]: Extent, [x, y]: Point) -> bool {
    x >= left && x <= right && y >= top && y <= bottom
}

fn wider([left, top, right, bottom]: Extent, by: f32) -> Extent {
    [left - by, top - by, right + by, bottom + by]
}

fn extent_of(points: &[Point]) -> Extent {
    let mut extent = NOWHERE;
    for point in points {
        include(&mut extent, *point);
    }
    extent
}

fn on_curve([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let s = 1.0 - t;
    s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
}

fn toward([a, others @ ..]: [Point; 4]) -> Point {
    let ways = others.map(|[x, y]| [x - a[0], y - a[1]]);
    ways.into_iter()
        .find(|&way| way != [0.0; 2])
        .unwrap_or_default()
}

fn turns([a, b, c, d]: [f32; 4]) -> [f32; 2] {
    let (p, q, r) = (d - a + 3.0 * (b - c), a - 2.0 * b + c, b - a);
    let root = (q * q - p * r).max(0.0).sqrt();
    let sum = -(q + root.copysign(q));
    [sum / p, r / sum]
}

struct Path<'p> {
    verbs: &'p [u8],
    points: &'p [Point],
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Ending {
    Open,
    Closed,
}

struct Line {
    ends: [Point; 2],
    toward: Point,
    is_within: bool,
    ending: Option<Ending>,
}

#[derive(Clone, Copy)]
struct Run {
    way: Point,
    len: f32,
    along: f32,
    beside: f32,
}

fn length(by: Point) -> f32 {
    let [x, y] = by.map(f64::from);
    (x * x + y * y).sqrt() as f32
}

fn dot([ax, ay]: Point, [bx, by]: Point) -> f32 {
    ax * bx + ay * by
}

impl Run {
    fn new(line: &Line, [x, y]: Point) -> Option<Self> {
        let ([[x0, y0], [x1, y1]], [dx, dy]) = (line.ends, line.toward);
        let (size, from) = (length([dx, dy]), [x - x0, y - y0]);
        let way @ [ux, uy] = [dx / size, dy / size];
        (size > 0.0).then(|| Self {
            way,
            len: length([x1 - x0, y1 - y0]),
            along: dot(from, way),
            beside: dot(from, [uy, -ux]),
        })
    }

    fn covers(&self, half: f32) -> bool {
        self.along >= 0.0 && self.along <= self.len && self.beside.abs() <= half
    }

    fn joins(&self, next: &Self, half: f32, join: u8, limit: f32) -> bool {
        let past = self.along - self.len;
        if past < 0.0 || next.along > 0.0 {
            return false;
        }
        let ([ux, uy], [vx, vy]) = (self.way, next.way);
        let (cos, sin) = (ux * vx + uy * vy, ux * vy - uy * vx);
        let [out, next_out] = [self.beside, next.beside].map(|by| by.copysign(by * sin));
        if join == ROUND {
            return length([past, self.beside]) <= half;
        }
        let cos_half = ((1.0 + cos) / 2.0).max(0.0).sqrt();
        if join == MITER && limit * cos_half >= 1.0 {
            return out <= half && next_out <= half;
        }
        if cos >= 0.0 {
            out + next_out <= half * (1.0 + cos)
        } else {
            past - next.along <= half * sin.abs()
        }
    }
}

fn caps(past: f32, beside: f32, half: f32, cap: u8) -> bool {
    match cap {
        BUTT => false,
        ROUND => past >= 0.0 && length([past, beside]) <= half,
        _ => past >= 0.0 && past <= half && beside.abs() <= half,
    }
}

impl Path<'_> {
    fn pieces(
        &self,
        closes_all: bool,
        mut each: impl FnMut(&[Point], Option<Ending>) -> ControlFlow<()>,
    ) {
        let (mut verbs, mut points) = (self.verbs, self.points);
        while !verbs.is_empty() {
            let len = 1 + verbs[1..].iter().take_while(|&&verb| verb >= 2).count();
            let is_closed = verbs.get(len) == Some(&0);
            let (part, rest) = verbs.split_at(len);
            verbs = &rest[usize::from(is_closed)..];
            let Some((&start, more)) = points.split_first() else {
                return;
            };
            points = more;
            let ending = if is_closed || closes_all {
                Ending::Closed
            } else {
                Ending::Open
            };
            let mut at = start;
            for (nth, verb) in part.iter().enumerate().skip(1) {
                let count = if *verb == 2 { 1 } else { 3 };
                let Some((to, more)) = points.split_at_checked(count) else {
                    return;
                };
                points = more;
                let mut piece = [at; 4];
                piece[1..=count].copy_from_slice(to);
                at = to[count - 1];
                let is_last = nth + 1 == len && (ending == Ending::Open || at == start);
                if each(&piece[..=count], is_last.then_some(ending)).is_break() {
                    return;
                }
            }
            let is_apart = len > 1 && ending == Ending::Closed && at != start;
            if is_apart && each(&[at, start], Some(ending)).is_break() {
                return;
            }
        }
    }

    fn extent(&self, from: Place) -> Extent {
        let mut extent = NOWHERE;
        self.pieces(false, |piece, _| {
            let mut seen = [[0.0; 2]; 4];
            for (seen, point) in seen.iter_mut().zip(piece) {
                *seen = from.of(*point);
            }
            let seen = &seen[..piece.len()];
            include(&mut extent, seen[0]);
            include(&mut extent, seen[seen.len() - 1]);
            if let &[a, b, c, d] = seen {
                if !(is_in(extent, b) && is_in(extent, c)) {
                    let axes = [0, 1].map(|axis| [a[axis], b[axis], c[axis], d[axis]]);
                    for t in axes.into_iter().flat_map(turns) {
                        if t > 0.0 && t < 1.0 {
                            include(&mut extent, axes.map(|axis| on_curve(axis, t)));
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        });
        extent
    }

    fn lines(
        &self,
        closes_all: bool,
        near: f32,
        steps: &mut usize,
        matters: impl Fn(Extent) -> bool,
        mut each: impl FnMut(Line) -> ControlFlow<()>,
    ) -> Result<(), Refused> {
        let mut is_over = false;
        self.pieces(closes_all, |piece, ending| {
            let (first, last) = (piece[0], piece[piece.len() - 1]);
            let mut count = 1.0;
            let mut turns = None;
            if let &[a, b, c, d] = piece {
                if matters(extent_of(piece)) {
                    let bend = |a: Point, b: Point, c: Point| {
                        length([a[0] - 2.0 * b[0] + c[0], a[1] - 2.0 * b[1] + c[1]])
                    };
                    let most = bend(a, b, c).max(bend(b, c, d));
                    count = (0.75 * most / near).sqrt().ceil().clamp(1.0, MAX_LINES);
                    turns = Some([toward([a, b, c, d]), toward([d, c, b, a]).map(|by| -by)]);
                }
            }
            let Some(left) = steps.checked_sub(count as usize) else {
                is_over = true;
                return ControlFlow::Break(());
            };
            *steps = left;
            if let Some([toward, _]) = turns {
                each(Line {
                    ends: [first; 2],
                    toward,
                    is_within: false,
                    ending: None,
                })?;
            }
            let mut from = first;
            for nth in 1..=count as u32 {
                let is_last = nth == count as u32;
                let to = match *piece {
                    [a, b, c, d] if !is_last => {
                        let t = nth as f32 / count;
                        [0, 1].map(|axis| on_curve([a[axis], b[axis], c[axis], d[axis]], t))
                    }
                    _ => last,
                };
                each(Line {
                    ends: [from, to],
                    toward: [to[0] - from[0], to[1] - from[1]],
                    is_within: turns.is_some(),
                    ending: ending.filter(|_| is_last && turns.is_none()),
                })?;
                from = to;
            }
            if let Some([_, toward]) = turns {
                each(Line {
                    ends: [last; 2],
                    toward,
                    is_within: true,
                    ending,
                })?;
            }
            ControlFlow::Continue(())
        });

        if is_over {
            Err(TOO_MUCH)
        } else {
            Ok(())
        }
    }

    fn fills(&self, spot: Spot, is_even_odd: bool, steps: &mut usize) -> Result<bool, Refused> {
        let [x, y] = spot.at;
        let mut windings = 0;
        let matters = |extent| is_in(extent, spot.at);
        self.lines(true, NEAR * spot.unit, steps, matters, |line| {
            let [[x0, y0], [x1, y1]] = line.ends;
            if (y0 <= y) != (y1 <= y) && x0 + (y - y0) / (y1 - y0) * (x1 - x0) > x {
                windings += if y0 <= y { 1 } else { -1 };
            }
            ControlFlow::Continue(())
        })?;

        Ok(if is_even_odd {
            windings % 2 != 0
        } else {
            windings != 0
        })
    }

    fn strokes(&self, spot: Spot, look: &Look, steps: &mut usize) -> Result<bool, Refused> {
        let (half, reach) = (look.width / 2.0, look.reach());
        let matters = |extent| is_in(wider(extent, reach), spot.at);
        let joins = |from: &Run, to: &Run, join| from.joins(to, half, join, look.miter_limit);
        let mut runs: Option<[Run; 2]> = None;
        let mut is_there = false;
        self.lines(false, NEAR * spot.unit, steps, matters, |line| {
            if let Some(run) = Run::new(&line, spot.at) {
                let join = if line.is_within { ROUND } else { look.join };
                is_there =
                    run.covers(half) || runs.is_some_and(|[_, last]| joins(&last, &run, join));
                runs = Some([runs.map_or(run, |[first, _]| first), run]);
            }
            if let Some(ending) = line.ending {
                is_there |= match (runs.take(), ending) {
                    (Some([first, last]), Ending::Closed) => joins(&last, &first, look.join),
                    (Some([first, last]), Ending::Open) => {
                        caps(-first.along, first.beside, half, look.cap)
                            || caps(last.along - last.len, last.beside, half, look.cap)
                    }
                    (None, _) => {
                        let [x, y] = [0, 1].map(|axis| spot.at[axis] - line.ends[0][axis]);
                        caps(x.abs(), y, half, look.cap)
                    }
                };
            }
            if is_there {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })?;

        Ok(is_there)
    }
}

impl Look {
    fn reach(&self) -> f32 {
        let tip = if self.join == MITER {
            self.miter_limit
        } else {
            0.0
        };
        self.width / 2.0 * tip.max(std::f32::consts::SQRT_2)
    }
}

impl Scene {
    fn path_of(&self, slot: usize) -> Path<'_> {
        const { assert!(size_of::<tvg::Tvg_Path_Command>() == 1 && size_of::<tvg::Tvg_Point>() == 8) }
        let (mut verbs, mut points) = (ptr::null(), ptr::null());
        let (mut verb_count, mut point_count) = (0, 0);
        unsafe {
            let paint = self.nodes[slot].paint;
            tvg::tvg_shape_get_path(
                paint,
                &mut verbs,
                &mut verb_count,
                &mut points,
                &mut point_count,
            );
            if verb_count == 0 || point_count == 0 {
                return Path {
                    verbs: &[],
                    points: &[],
                };
            }
            Path {
                verbs: slice::from_raw_parts(verbs.cast(), verb_count as usize),
                points: slice::from_raw_parts(points.cast(), point_count as usize),
            }
        }
    }

    fn extent(&mut self, slot: usize) -> Result<Extent, Refused> {
        match self.nodes[slot].kind {
            Kind::Shape => {}
            Kind::Text(index) => return self.text_extent(index),
            Kind::Picture(index) => return Ok(self.pictures[index].extent()),
            Kind::Animation(index) => return Ok(self.sprites[index].extent()),
            Kind::Group | Kind::Gradient(_) | Kind::Sound | Kind::Playback => return Ok(NOWHERE),
        }
        if self.nodes[slot].flags & BOXED == 0 {
            let half = self.looks[slot].width / 2.0;
            let path = self.path_of(slot);
            let steps = path.verbs.len();
            self.extents[slot] = wider(path.extent(Place::HERE), half);
            self.nodes[slot].flags |= BOXED;
            self.spend(steps)?;
        }
        Ok(self.extents[slot])
    }

    fn place(&self, slot: usize) -> Place {
        let node = &self.nodes[slot];
        let [x, y] = node.position;
        if node.flags & FORMED == 0 {
            Place([1.0, 0.0, 0.0, 1.0, x, y])
        } else {
            let ([a, b, c, d], [x, y]) = self.forms[slot].place(node.position);
            Place([a, b, c, d, x, y])
        }
    }

    fn place_around(&self, slot: usize) -> Place {
        let mut place = Place::HERE;
        let mut at = slot;
        while let Some(group) = self.group_around(at) {
            place = self.place(group).after(place);
            at = group;
        }

        place
    }

    fn group_around(&self, slot: usize) -> Option<usize> {
        let mut at = slot;
        while self.nodes[at].flags & (CLIP | MASK) != 0 {
            at = self.links[at].parent as usize;
        }
        let group = self.links[at].parent;

        (group != NONE).then_some(group as usize)
    }

    #[inline(always)]
    fn next_drawn(&self, top: usize, at: usize, goes_in: bool) -> Option<(usize, Option<usize>)> {
        if goes_in && self.nodes[at].kind == Kind::Group {
            let first = match self.last_cover(at) {
                NONE => self.links[at].first_child,
                last => self.links[last as usize].next,
            };
            if first != NONE {
                return Some((first as usize, None));
            }
        }
        let (mut at, mut up) = (at, 0);
        while at != top {
            let links = &self.links[at];
            if links.next != NONE {
                return Some((links.next as usize, Some(up)));
            }
            (at, up) = (links.parent as usize, up + 1);
        }
        None
    }

    pub(crate) fn bounds(&mut self, id: u32) -> Result<Option<[f32; 4]>, Refused> {
        let top = self.slot(id)?;
        let mut places = std::mem::take(&mut self.places);
        places.clear();
        places.push(self.place_around(top));
        let (mut at, mut extent) = (top, NOWHERE);
        loop {
            self.spend(1)?;
            let place = places[places.len() - 1].after(self.place(at));
            if self.nodes[at].kind != Kind::Group {
                self.include_node(&mut extent, at, place)?;
            }
            match self.next_drawn(top, at, true) {
                Some((next, up)) => {
                    match up {
                        None => places.push(place),
                        Some(up) => places.truncate(places.len() - up),
                    }
                    at = next;
                }
                None => break,
            }
        }
        self.places = places;
        let [left, top, right, bottom] = extent;

        Ok((left <= right).then_some([left, top, right - left, bottom - top]))
    }

    fn include_node(
        &mut self,
        extent: &mut Extent,
        slot: usize,
        place: Place,
    ) -> Result<(), Refused> {
        let [left, top, right, bottom] = self.extent(slot)?;
        let Place([a, b, c, d, ..]) = place;
        if left > right {
            return Ok(());
        }
        let is_straight = (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0);
        if is_straight || self.nodes[slot].kind != Kind::Shape {
            for corner in [[left, top], [right, top], [right, bottom], [left, bottom]] {
                include(extent, place.of(corner));
            }
            return Ok(());
        }
        let half = self.looks[slot].width / 2.0;
        let path = self.path_of(slot);
        let steps = path.verbs.len();
        let [left, top, right, bottom] = path.extent(place);
        let (wide, high) = (half * length([a, c]), half * length([b, d]));
        include(extent, [left - wide, top - high]);
        include(extent, [right + wide, bottom + high]);

        self.spend(steps)
    }

    pub(crate) fn contains(&mut self, id: u32, at: Point) -> Result<bool, Refused> {
        let at = finite(at)?;
        let top = self.slot(id)?;
        let spot = Spot { at, unit: 1.0 };
        let Some(within) = spot.into(self.place_around(top)) else {
            return Ok(false);
        };

        Ok(self.find(top, within, false)?.is_some() && self.is_in_clips_around(top, spot)?)
    }

    fn is_in_clips_around(&mut self, slot: usize, spot: Spot) -> Result<bool, Refused> {
        let mut at = slot;
        while let Some(group) = self.group_around(at) {
            at = group;
            if self.cover_of(group, CLIP) == NONE {
                continue;
            }
            self.spend(MAX_DEPTH)?;
            let within = spot.into(self.place_around(group));
            if !within.map_or(Ok(false), |within| self.is_in_clip(group, within))? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    pub(crate) fn pick(&mut self, at: Point) -> Result<Option<u32>, Refused> {
        let spot = Spot {
            at: finite(at)?,
            unit: 1.0,
        };
        let Some(mut slot) = self.find(ROOT as usize, spot, true)? else {
            return Ok(None);
        };
        while self.nodes[slot].flags & HELD == 0 {
            slot = self.links[slot].parent as usize;
        }

        Ok(Some(self.nodes[slot].id))
    }

    fn find(&mut self, top: usize, spot: Spot, is_seen: bool) -> Result<Option<usize>, Refused> {
        let mut spots = std::mem::take(&mut self.spots);
        spots.clear();
        spots.push(spot);
        let (mut at, mut found) = (top, None);
        loop {
            self.spend(1)?;
            let spot = spots[spots.len() - 1];
            let node = &self.nodes[at];
            let (kind, flags) = (node.kind, node.flags);
            let counts = !is_seen || (flags & HIDDEN == 0 && node.opacity > 0);
            let within = if counts && (flags & COVERED == 0 || self.is_in_clip(at, spot)?) {
                spot.into(self.place(at))
            } else {
                None
            };
            if let Some(within) = within.filter(|_| kind != Kind::Group) {
                if self.is_at(at, within, false)? {
                    found = Some(at);
                    break;
                }
            }
            match (self.next_drawn(top, at, within.is_some()), within) {
                (Some((next, None)), Some(within)) => {
                    spots.push(within);
                    at = next;
                }
                (Some((next, up)), _) => {
                    spots.truncate(spots.len() - up.unwrap_or(0));
                    at = next;
                }
                (None, _) => break,
            }
        }
        self.spots = spots;

        Ok(found)
    }

    fn is_in_clip(&mut self, slot: usize, spot: Spot) -> Result<bool, Refused> {
        let mut clip = self.cover_of(slot, CLIP);
        while clip != NONE {
            self.spend(1)?;
            let Some(within) = spot.into(self.place(clip as usize)) else {
                return Ok(false);
            };
            if !self.is_at(clip as usize, within, true)? {
                return Ok(false);
            }
            clip = self.cover_of(clip as usize, CLIP);
        }

        Ok(true)
    }

    fn is_at(&mut self, slot: usize, spot: Spot, is_clip: bool) -> Result<bool, Refused> {
        let extent = self.extent(slot)?;
        if self.nodes[slot].kind != Kind::Shape {
            return Ok(is_in(extent, spot.at));
        }
        let look = self.looks[slot];
        let half = look.width / 2.0;
        if !is_in(wider(extent, look.reach() - half), spot.at) {
            return Ok(false);
        }
        let (flags, color) = (self.nodes[slot].flags, self.nodes[slot].color);
        let (is_filled, is_stroked) = if is_clip {
            (half == 0.0, half > 0.0)
        } else {
            (
                flags & FILLED != 0 || color & 0xFF != 0,
                half > 0.0 && (flags & STROKED != 0 || look.color & 0xFF != 0),
            )
        };
        let mut steps = self.work;
        let path = self.path_of(slot);
        let is_there = (is_filled && path.fills(spot, flags & EVEN_ODD != 0, &mut steps)?)
            || (is_stroked && path.strokes(spot, &look, &mut steps)?);
        self.work = steps;

        Ok(is_there)
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::tests::{Canvas, SIDE};
    use super::super::{Along, SLOT_MASK};
    use super::*;
    use crate::assets::Assets;
    use crate::{ColorSpace, Player};

    struct Dice(u32);

    impl Dice {
        fn roll(&mut self, below: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 >> 4) % below
        }

        fn between(&mut self, low: f32, high: f32) -> f32 {
            low + (high - low) * self.roll(10_000) as f32 / 10_000.0
        }

        fn point(&mut self) -> Point {
            [self.between(-20.0, 20.0), self.between(-20.0, 20.0)]
        }
    }

    fn player() -> Player {
        let mut player = Player::new();
        let abgr = ColorSpace::ABGR8888;
        player.set_sw_target(SIDE, SIDE, abgr).unwrap();
        player
    }

    fn made(scene: &mut Scene, kind: Kind) -> u32 {
        let id = scene.reserve().unwrap();
        scene.create(id, kind).unwrap();
        id
    }

    fn shape(scene: &mut Scene, dice: &mut Dice) -> u32 {
        let id = made(scene, Kind::Shape);
        for _ in 0..=dice.roll(2) {
            if dice.roll(4) == 0 {
                let [[x, y], [w, h]] = [dice.point(), dice.point()];
                scene.ellipse(id, [x, y, w.abs(), h.abs()]).unwrap();
                continue;
            }
            scene.move_to(id, dice.point()).unwrap();
            for _ in 0..2 + dice.roll(4) {
                if dice.roll(2) == 0 {
                    scene.line_to(id, dice.point()).unwrap();
                } else {
                    let [[a, b], [c, d], [x, y]] = [dice.point(), dice.point(), dice.point()];
                    scene.cubic_to(id, [a, b, c, d, x, y]).unwrap();
                }
            }
            if dice.roll(2) == 0 {
                scene.close(id).unwrap();
            }
        }
        scene.set_fill_rule(id, dice.roll(2)).unwrap();
        id
    }

    fn styled(scene: &mut Scene, dice: &mut Dice, id: u32) {
        let (style, limit) = ([dice.roll(3), dice.roll(3)], dice.between(1.0, 6.0));
        scene.set_stroke_style(id, style, limit).unwrap();
    }

    fn put(scene: &mut Scene, dice: &mut Dice, id: u32, middle: f32) {
        let at = [
            dice.between(-9.0, 9.0) + middle,
            dice.between(-9.0, 9.0) + middle,
        ];
        scene.set_position(id, at).unwrap();
        if dice.roll(2) == 0 {
            let by = dice.between(0.6, 1.5);
            scene.set_scale(id, [by, by]).unwrap();
            scene.set_rotation(id, dice.between(-4.0, 4.0)).unwrap();
            scene.set_pivot(id, dice.point()).unwrap();
        }
    }

    const ZOOM: u32 = 8;
    const WIDE: u32 = SIDE * ZOOM;

    #[test]
    fn what_is_found_is_what_is_drawn() {
        let _player = player();
        let (mut seen, mut wrong) = ([0; 2], vec![]);
        for seed in 1..=400 {
            let mut dice = Dice(0x9E37_79B1_u32.wrapping_mul(seed));
            let mut scene = Scene::new(Assets::default()).unwrap();
            let (mut parent, mut shapes) = (ROOT, vec![]);
            for nth in 0..1 + dice.roll(3) {
                if dice.roll(2) == 0 {
                    let group = made(&mut scene, Kind::Group);
                    put(
                        &mut scene,
                        &mut dice,
                        group,
                        if nth == 0 { 30.0 } else { 0.0 },
                    );
                    scene.add(parent, group).unwrap();
                    parent = group;
                }
                let id = shape(&mut scene, &mut dice);
                put(
                    &mut scene,
                    &mut dice,
                    id,
                    if parent == ROOT { 30.0 } else { 0.0 },
                );
                let is_stroked = dice.roll(2) == 0;
                if is_stroked {
                    styled(&mut scene, &mut dice, id);
                    scene.stroke(id, dice.between(3.0, 9.0), 0xFF).unwrap();
                }
                if !is_stroked || dice.roll(2) == 0 {
                    scene.fill(id, 0xFF00_00FF).unwrap();
                }
                scene.add(parent, id).unwrap();
                shapes.push(id);
                if dice.roll(3) == 0 {
                    let clip = shape(&mut scene, &mut dice);
                    put(
                        &mut scene,
                        &mut dice,
                        clip,
                        if parent == ROOT { 30.0 } else { 0.0 },
                    );
                    let of = if parent != ROOT && dice.roll(2) == 0 {
                        parent
                    } else {
                        id
                    };
                    if of == parent {
                        put(&mut scene, &mut dice, clip, 30.0);
                    }
                    if dice.roll(4) == 0 {
                        styled(&mut scene, &mut dice, clip);
                        scene.stroke(clip, 8.0, 0xFF).unwrap();
                    }
                    scene.set_clip(of, Some(clip)).unwrap();
                }
                if dice.roll(8) == 0 {
                    scene.set_visible(id, false).unwrap();
                }
                if dice.roll(8) == 0 {
                    scene.set_opacity(id, 0.0).unwrap();
                }
            }
            let pixels = Canvas::zoomed(&scene, ZOOM).draw(&mut scene);
            for nth in 0..SIDE * SIDE {
                let [x, y] = [nth % SIDE, nth / SIDE].map(|at| at * ZOOM + ZOOM / 2);
                let around = (0..9).map(|nth| (x + nth % 3 - 1, y + nth / 3 - 1));
                let mut alphas = around.map(|(x, y)| pixels[(y * WIDE + x) as usize] >> 24);
                let alpha = alphas.next().unwrap();
                if !alphas.all(|other| other == alpha) || !matches!(alpha, 0 | 255) {
                    continue;
                }
                seen[usize::from(alpha == 255)] += 1;
                let at = [x, y].map(|at| (at as f32 + 0.5) / ZOOM as f32);
                let is_found = scene.pick(at).unwrap().is_some();
                if is_found != (alpha == 255) {
                    wrong.push((seed, at));
                }
                if nth % 7 == 0 {
                    let mut has = |id: u32| scene.contains(id, at).unwrap();
                    let any = shapes.iter().any(|id| has(*id));
                    assert_eq!(any, has(ROOT), "of seed {seed}: {at:?}");
                }
            }
        }
        assert!(seen.iter().all(|&count| count > 50_000), "{seen:?}");
        let all: usize = seen.iter().sum();
        assert!(wrong.len() * 50_000 < all, "of {all}: {wrong:?}");
    }

    #[test]
    fn bounds_are_where_it_is_drawn() {
        let _player = player();
        let mut compared = 0;
        for seed in 1..=300 {
            let mut dice = Dice(0x9E37_79B1_u32.wrapping_mul(seed));
            let mut scene = Scene::new(Assets::default()).unwrap();
            let group = made(&mut scene, Kind::Group);
            put(&mut scene, &mut dice, group, 30.0);
            scene.set_scale(group, [0.4, 0.4]).unwrap();
            scene.add(ROOT, group).unwrap();
            for _ in 0..1 + dice.roll(2) {
                let id = shape(&mut scene, &mut dice);
                put(&mut scene, &mut dice, id, 0.0);
                scene.fill(id, 0xFF).unwrap();
                if dice.roll(2) == 0 {
                    scene.set_stroke_style(id, [1, 1], 4.0).unwrap();
                    scene.stroke(id, dice.between(3.0, 9.0), 0xFF).unwrap();
                }
                scene.add(group, id).unwrap();
            }
            let pixels = Canvas::zoomed(&scene, ZOOM).draw(&mut scene);
            let mut drawn = NOWHERE;
            for (nth, pixel) in (0..).zip(&pixels) {
                if *pixel != 0 {
                    let [x, y] = [nth % WIDE, nth / WIDE];
                    include(&mut drawn, [x, y].map(|at| at as f32 / ZOOM as f32));
                    include(&mut drawn, [x + 1, y + 1].map(|at| at as f32 / ZOOM as f32));
                }
            }
            let [x, y, w, h] = scene.bounds(group).unwrap().unwrap();
            if !is_in([0.0, 0.0, SIDE as f32, SIDE as f32], [x, y])
                || !is_in([0.0, 0.0, SIDE as f32, SIDE as f32], [x + w, y + h])
            {
                continue;
            }
            compared += 1;
            for (is, was) in [x, y, x + w, y + h].into_iter().zip(drawn) {
                assert!(
                    (is - was).abs() < 0.5,
                    "of seed {seed}: {:?} {drawn:?}",
                    [x, y, x + w, y + h]
                );
            }
        }
        assert!(compared > 100, "{compared}");
    }

    #[test]
    fn a_place_is_looked_for_as_it_is_said() {
        let _player = player();
        let mut scene = Scene::new(Assets::default()).unwrap();
        let square = |scene: &mut Scene, parent: u32| {
            let id = made(scene, Kind::Shape);
            scene.rect(id, [0.0, 0.0, 20.0, 20.0, 0.0]).unwrap();
            scene.fill(id, 0xFF).unwrap();
            scene.add(parent, id).unwrap();
            id
        };
        let low = square(&mut scene, ROOT);
        let group = made(&mut scene, Kind::Group);
        scene.add(ROOT, group).unwrap();
        let high = square(&mut scene, group);
        let at = [10.0, 10.0];
        assert_eq!(scene.pick(at), Ok(Some(high)));
        scene.insert_before(ROOT, group, low).unwrap();
        assert_eq!(scene.pick(at), Ok(Some(low)));
        scene.set_opacity(low, 0.0).unwrap();
        assert_eq!(scene.pick(at), Ok(Some(high)));
        assert_eq!(scene.contains(low, at), Ok(true));
        scene.set_visible(group, false).unwrap();
        assert_eq!(scene.pick(at), Ok(None));
        assert_eq!(scene.contains(group, at), Ok(true));
        assert_eq!(scene.bounds(group), Ok(Some([0.0, 0.0, 20.0, 20.0])));
        scene.set_visible(group, true).unwrap();
        scene.release(high).unwrap();
        assert_eq!(scene.pick(at), Ok(Some(group)));
        scene.release(group).unwrap();
        assert_eq!(scene.pick(at), Ok(Some(ROOT)));
        let last = square(&mut scene, ROOT);
        scene.fill(last, 0xFFFF_FF00).unwrap();
        assert_eq!(scene.contains(last, at), Ok(false));
        let gradient = scene.reserve().unwrap();
        scene
            .create_gradient(gradient, Along::Line([0.0, 0.0, 9.0, 9.0]))
            .unwrap();
        let stops = [(0.0, 0xFF), (1.0, 0xFF)].into_iter();
        scene.set_stops(gradient, stops).unwrap();
        scene.fill_gradient(last, gradient).unwrap();
        assert_eq!(scene.contains(last, at), Ok(true));
        let cover = square(&mut scene, ROOT);
        scene.set_position(cover, [100.0, 0.0]).unwrap();
        scene.set_mask(last, Some(cover), 0).unwrap();
        assert_eq!(scene.contains(last, at), Ok(true));
        scene.set_clip(last, Some(cover)).unwrap();
        assert_eq!(scene.contains(last, at), Ok(false));
        let [outer, inner] = [ROOT, group].map(|_| made(&mut scene, Kind::Group));
        scene.add(ROOT, outer).unwrap();
        scene.set_position(outer, [200.0, 0.0]).unwrap();
        scene.add(outer, inner).unwrap();
        scene.set_scale(inner, [2.0, 2.0]).unwrap();
        let within = square(&mut scene, inner);
        let (left, right) = ([210.0, 10.0], [230.0, 10.0]);
        let clip = square(&mut scene, ROOT);
        scene.set_position(clip, [220.0, 0.0]).unwrap();
        for id in [within, inner, outer] {
            assert_eq!(scene.contains(id, left), Ok(true));
            scene.set_clip(outer, Some(clip)).unwrap();
            assert_eq!(scene.contains(id, left), Ok(false));
            assert_eq!(scene.contains(id, right), Ok(true));
            scene.set_clip(outer, None).unwrap();
        }
        scene.set_position(last, [50.0, 50.0]).unwrap();
        assert_eq!(scene.bounds(cover), Ok(Some([100.0, 0.0, 20.0, 20.0])));
        scene.set_clip(last, None).unwrap();
        scene.set_scale(last, [0.0, 1.0]).unwrap();
        assert_eq!(scene.contains(last, [50.0, 60.0]), Ok(false));
        scene.set_scale(last, [1.0, 1.0]).unwrap();
        scene.clear_path(last).unwrap();
        assert_eq!(scene.bounds(last), Ok(None));
        scene.rect(last, [0.0, 0.0, 5.0, 5.0, 0.0]).unwrap();
        assert_eq!(scene.bounds(last), Ok(Some([50.0, 50.0, 5.0, 5.0])));
        scene.stroke(last, 4.0, 0xFF).unwrap();
        assert_eq!(scene.bounds(last), Ok(Some([48.0, 48.0, 9.0, 9.0])));
        assert!(scene.pick([f32::NAN, 0.0]).is_err());
        assert_eq!(last & SLOT_MASK, last);
    }
}
