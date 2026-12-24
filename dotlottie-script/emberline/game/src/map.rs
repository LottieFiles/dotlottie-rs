//! The levels, as lanterns on a string: those that are done are lit.

use dotlottie_script::{Group, Path, Point, Shape, Size};
use emberline_core::level::{Hour, LEVELS};

use crate::{
    dress::paper,
    geo::{ease, p, smooth, P},
    glow::light,
    signs::{band, Line, Room, PAPER},
};

pub const COUNT: usize = LEVELS.len();

pub const fn hour(hour: Hour) -> &'static str {
    match hour {
        Hour::Dusk => "DUSK",
        Hour::Night => "NIGHT",
        Hour::Dawn => "DAWN",
    }
}

struct Hung {
    group: Group,
    bright: Shape,
    halo: Shape,
    dots: [[Shape; 2]; 3],
    /// How large it is, as the one that is chosen is larger.
    size: f32,
}

pub struct Map {
    stage: Size,
    group: Group,
    /// Before it are the lights, that fade by themselves.
    shade: Shape,
    rope: Shape,
    hung: Vec<Hung>,
    name: Line,
    under: Line,
    hint: Line,
    seen: f32,
    said: Option<(usize, bool)>,
}

impl Map {
    pub fn new(stage: Size, over: &Group) -> Self {
        let group = Group::new();
        let shade = band(-120.0, 700.0, [0.16, 0.99], 0xD8);
        let rope = Shape::new();
        rope.stroke(2.0, 0xE8CD_C0B0);
        group.add(&rope);
        over.add(&shade);
        let hung = (0..COUNT).map(|nth| {
            let halo = light(66.0, 0xFF9A_40FF, 0x90);
            let (own, [_, bright]) = paper(nth);
            let dots = std::array::from_fn(|nth| {
                [0xFFF3_E238u32, 0xFFC0_62FF].map(|color| {
                    let dot = Shape::new();
                    dot.ellipse((nth as f32 - 1.0) * 9.0, 56.0, 2.7, 2.7).fill(color);
                    own.add(&dot);
                    dot
                })
            });
            over.add(&halo);
            group.add(&own);

            Hung { group: own, bright, halo, dots, size: 1.0 }
        });
        let hung = hung.collect();
        let name = Line::new(26.0, PAPER, 0.5);
        let under = Line::new(13.0, 0xE8CD_C0FF, 0.5).space(1.35);
        let hint = Line::new(14.0, PAPER, 0.5);
        group.add(&name.node).add(&under.node).add(&hint.node);
        over.add(&group);

        Self { stage, group, shade, rope, hung, name, under, hint, seen: 0.0, said: None }
    }

    /// Where a lantern hangs from.
    fn at(&self, nth: f32) -> P {
        let room = Room::now(self.stage);
        let t = (nth - (COUNT - 1) as f32 * 0.5) / (COUNT - 1) as f32;

        p(room.middle() + room.wide * 0.78 * t, room.top + room.high - (158.0 + 22.0 * 4.0 * t * t) * room.large)
    }

    /// The lantern that is tapped there.
    pub fn pick(&self, at: Point) -> Option<usize> {
        let room = Room::now(self.stage);
        let far = |nth: usize| (self.at(nth as f32) + p(0.0, 30.0 * room.large) - p(at.x, at.y)).length();
        let near = (0..COUNT).min_by(|one, other| far(*one).total_cmp(&far(*other)))?;

        (far(near) < 48.0 * room.large).then_some(near)
    }

    /// `won` is how many flames each level has, or 0 where it is not done.
    pub fn see(&mut self, delta: f32, time: f32, is_there: bool, chosen: usize, won: &[u8; COUNT], is_touch: bool, path: &mut Path) {
        ease(&mut self.seen, if is_there { 1.0 } else { 0.0 }, 6.0, delta);
        let is_seen = self.seen > 0.01;
        self.group.set_visible(is_seen).set_opacity(self.seen);
        self.shade.set_visible(is_seen).set_opacity(self.seen);
        if !is_seen {
            self.hung.iter().for_each(|hung| {
                hung.halo.set_visible(false);
            });
            return;
        }
        let room = Room::now(self.stage);
        let large = room.large;
        let foot = room.top + room.high;
        self.shade.set_position(room.middle(), foot - 128.0 * large).set_scale(1.0, large);
        path.clear();
        let from = self.at(-1.6);
        path.move_to(from.x, from.y);
        for nth in 0..=22 {
            let to = self.at(nth as f32 * 0.5 - 1.5);
            path.line_to(to.x, to.y);
        }
        path.give_to(&self.rope);
        for nth in 0..COUNT {
            let at = self.at(nth as f32);
            let is_chosen = nth == chosen;
            let hung = &mut self.hung[nth];
            ease(&mut hung.size, if is_chosen { 1.35 } else { 0.92 }, 12.0, delta);
            let size = hung.size * (1.0 + (large - 1.0) * 0.5);
            let sway = 0.05 * (time * 1.4 + nth as f32 * 0.9).sin() + if is_chosen { 0.05 * (time * 3.1).sin() } else { 0.0 };
            hung.group.set_position(at.x, at.y).set_scale(size, size).set_rotation(sway);
            let flicker = 1.0 + 0.06 * (time * 9.0 + nth as f32 * 2.1).sin();
            let bright = if won[nth] > 0 { 1.0 } else if is_chosen { 0.55 } else { 0.0 };
            hung.bright.set_opacity((bright * flicker).min(1.0));
            hung.halo.set_visible(bright > 0.0).set_opacity((bright * flicker * 0.8 * self.seen).min(1.0));
            hung.halo.set_position(at.x, at.y + 28.0 * size).set_scale(size * flicker * 0.8, size * flicker * 0.8);
            for (flame, [dull, lit]) in hung.dots.iter().enumerate() {
                dull.set_visible(won[nth] > 0);
                lit.set_visible(flame < usize::from(won[nth]));
            }
        }
        if self.said != Some((chosen, is_touch)) {
            self.said = Some((chosen, is_touch));
            let level = &LEVELS[chosen];
            self.name.say(level.name);
            self.under.say(&format!("{}   {} OF {COUNT}", hour(level.hour), chosen + 1));
            self.hint.say(if is_touch { "TAP A LANTERN  choose        TAP ABOVE  run" } else { "LEFT  RIGHT  choose        SPACE  run" });
        }
        let lines = [(&self.name, 66.0), (&self.under, 43.0), (&self.hint, 19.0)];
        for (text, up) in lines {
            text.node.set_position(room.middle(), foot - up * large).set_scale(large, large);
        }
        self.hint.node.set_opacity(0.6 + 0.4 * smooth(-1.0, 1.0, (time * 3.0).sin()));
    }
}
