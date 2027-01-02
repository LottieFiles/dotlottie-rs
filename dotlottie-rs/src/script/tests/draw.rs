use std::collections::BTreeSet;
use std::fmt::Write;

use crate::assets::Assets;
use crate::renderer::tvg::*;
use crate::script::contract::{Function, How, Num, Param, FUNCTIONS};
use crate::script::{Script, ScriptError};
use crate::{ColorSpace, Fit, Layout, Player};

pub(super) const SIDE: u32 = 100;

pub(super) fn player() -> Player {
    let mut player = Player::new();
    player
        .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
        .unwrap();
    player
        .set_layout(Layout::new(Fit::None, [0.0, 0.0]))
        .unwrap();
    player.set_asset_resolver(super::kind::asset);
    player
}

pub(super) fn name_of(function: &Function) -> String {
    match function.name.split_once(']') {
        Some(("[constructor", of)) => format!("{of}.new"),
        Some(("[resource-drop", of)) => format!("{of}.drop"),
        Some((_, name)) => name.to_owned(),
        None if ["shape", "scene"].contains(&function.interface) => function.name.to_owned(),
        None => format!("{}.{}", function.interface, function.name),
    }
}

fn function(name: &str) -> (usize, &'static Function) {
    let mut functions = FUNCTIONS.iter().enumerate();
    functions
        .find(|(_, function)| name_of(function) == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

pub(super) fn script(frames: &[&str]) -> Vec<u8> {
    let (mut imports, mut data) = (String::new(), String::new());
    let mut names = BTreeSet::from(["n"]);
    let mut at = 1024;
    let is_drawn = |of: &str| !["inputs", "jobs", "workers"].contains(&of);
    let drawn = FUNCTIONS.iter().enumerate();
    for (nth, function) in drawn.filter(|(_, function)| is_drawn(function.interface)) {
        let num = |num: &Num| if *num == Num::I32 { "i32" } else { "f32" };
        let params: Vec<_> = function
            .params
            .iter()
            .flat_map(|param| param.flat())
            .map(num)
            .collect();
        writeln!(
            imports,
            r#"(import "dotlottie:script/{}@0.1.0" "{}" (func $f{nth} (param {}) (result {})))"#,
            function.interface,
            function.name,
            params.join(" "),
            function.result.as_ref().map(num).unwrap_or_default(),
        )
        .unwrap();
    }
    let mut bodies = String::new();
    for (frame, lines) in frames.iter().enumerate() {
        let mut body = String::new();
        for line in lines.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (gives, line) = line
                .split_once(" = ")
                .map_or((None, line), |(name, line)| (Some(name), line));
            if let (Some(name), Some(at)) = (gives, line.strip_prefix("load ")) {
                names.insert(name);
                writeln!(body, "(global.set ${name} (i32.load (i32.const {at})))").unwrap();
                continue;
            }
            let mut words = line.split_whitespace();
            let (nth, function) = function(words.next().unwrap());
            let mut args = String::new();
            for param in function.params {
                let word = words.next().unwrap_or_else(|| panic!("{line}: too few"));
                let list = |write: &mut dyn FnMut(&str)| {
                    word.trim_matches(['[', ']'])
                        .split(',')
                        .filter(|word| !word.is_empty())
                        .map(write)
                        .count()
                };
                let bits = |word: &str| match word.strip_prefix("0x") {
                    Some(hex) => u32::from_str_radix(hex, 16).unwrap(),
                    None => word.parse::<f32>().unwrap().to_bits(),
                };
                match param {
                    Param::F32 => write!(args, "(f32.const {word})").unwrap(),
                    Param::I32 if word.starts_with(|first: char| first.is_ascii_alphabetic()) => {
                        write!(args, "(global.get ${word})").unwrap();
                    }
                    Param::I32
                    | Param::ToTwo
                    | Param::ToThree
                    | Param::ToFour
                    | Param::ToFive
                    | Param::ToNine => {
                        write!(args, "(i32.const {word})").unwrap();
                    }
                    Param::Bytes if word.starts_with('\'') => {
                        let bytes = word.trim_matches('\'').replace('~', " ").into_bytes();
                        let hex: String =
                            bytes.iter().map(|byte| format!("\\{byte:02x}")).collect();
                        writeln!(data, r#"(data (i32.const {at}) "{hex}")"#).unwrap();
                        write!(args, "(i32.const {at}) (i32.const {})", bytes.len()).unwrap();
                        at += bytes.len().next_multiple_of(4);
                    }
                    Param::Bytes | Param::Words | Param::Pairs => {
                        let mut bytes = Vec::new();
                        let count = list(&mut |word| {
                            if *param == Param::Bytes {
                                bytes.push(word.parse().unwrap());
                            } else {
                                let numbers = word.split(':').map(bits);
                                bytes.extend(numbers.flat_map(u32::to_le_bytes));
                            }
                        });
                        let hex: String =
                            bytes.iter().map(|byte| format!("\\{byte:02x}")).collect();
                        writeln!(data, r#"(data (i32.const {at}) "{hex}")"#).unwrap();
                        write!(args, "(i32.const {at}) (i32.const {count})").unwrap();
                        at += bytes.len().next_multiple_of(4);
                    }
                }
            }
            assert!(words.next().is_none(), "{line}: too many");
            match gives {
                Some(name) => {
                    names.insert(name);
                    writeln!(body, "(global.set ${name} (call $f{nth} {args}))").unwrap();
                }
                None => writeln!(body, "(call $f{nth} {args})").unwrap(),
            }
        }
        writeln!(
            bodies,
            "(if (i32.eq (global.get $frame) (i32.const {frame})) (then {body}))"
        )
        .unwrap();
    }
    let globals: String = names
        .iter()
        .map(|name| format!("(global ${name} (mut i32) (i32.const 0))"))
        .collect();
    let [new, add] = ["node.new", "node.add"].map(|name| function(name).0);
    let root = FUNCTIONS
        .iter()
        .position(|function| function.how == How::Root)
        .unwrap();
    let text = format!(
        r#"(module {imports} (memory (export "memory") 1) {data} {globals}
        (global $frame (mut i32) (i32.const 0))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (global.set $n (call $f{new} (i32.const 1)))
            (call $f{add} (call $f{root}) (global.get $n)))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            {bodies}
            (global.set $frame (i32.add (global.get $frame) (i32.const 1)))))"#
    );
    wat::parse_str(&text).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

pub(super) fn scripted(frames: &[&str]) -> (Vec<u32>, bool) {
    let mut player = player();
    player
        .load_script_data(&script(frames), SIDE as f32, SIDE as f32)
        .unwrap();
    let mut is_drawn = false;
    for frame in frames {
        is_drawn = player.tick(10.0).unwrap();
        assert_eq!(player.script_error(), None, "{frame}");
    }

    (player.pixels().to_vec(), is_drawn)
}

fn direct(make: unsafe fn(Tvg_Paint)) -> Vec<u32> {
    let _player = player();
    let mut pixels = vec![0_u32; (SIDE * SIDE) as usize];
    unsafe {
        let canvas = tvg_swcanvas_create(Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
        let abgr = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
        tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), SIDE, SIDE, SIDE, abgr);
        let shape = tvg_shape_new();
        make(shape);
        let scene = tvg_scene_new();
        tvg_scene_add(scene, shape);
        tvg_canvas_add(canvas, scene);
        tvg_canvas_update(canvas);
        tvg_canvas_draw(canvas, true);
        tvg_canvas_sync(canvas);
        tvg_canvas_destroy(canvas);
    }
    pixels
}

const RED: &str = "0xFF0000FF";
const STAR: &str = "move-to n 50 5
    line-to n 79 95
    line-to n 5 38
    line-to n 95 38
    line-to n 21 95
    close n";
const ZIGZAG: &str = "move-to n 15 20
    line-to n 85 30
    line-to n 20 50
    line-to n 80 85
    stroke n 14 0xFF0000FF";
const SQUARE: &str = "rect n 20 20 60 60 0";
const RAINBOW: &str = "gradient.set-stops g [0:0xFF0000FF,0.4:0x00FF0080,1:0x0000FFFF]";

unsafe fn red(shape: Tvg_Paint) {
    tvg_shape_set_fill_color(shape, 255, 0, 0, 255);
}

unsafe fn star(shape: Tvg_Paint) {
    tvg_shape_move_to(shape, 50.0, 5.0);
    for [x, y] in [[79.0, 95.0], [5.0, 38.0], [95.0, 38.0], [21.0, 95.0]] {
        tvg_shape_line_to(shape, x, y);
    }
    tvg_shape_close(shape);
}

unsafe fn square(shape: Tvg_Paint) {
    tvg_shape_append_rect(shape, 20.0, 20.0, 60.0, 60.0, 0.0, 0.0, true);
}

unsafe fn stroke(shape: Tvg_Paint, width: f32) {
    tvg_shape_set_stroke_width(shape, width);
    tvg_shape_set_stroke_color(shape, 255, 0, 0, 255);
}

unsafe fn zigzag(shape: Tvg_Paint) {
    tvg_shape_move_to(shape, 15.0, 20.0);
    for [x, y] in [[85.0, 30.0], [20.0, 50.0], [80.0, 85.0]] {
        tvg_shape_line_to(shape, x, y);
    }
    stroke(shape, 14.0);
}

unsafe fn rainbow(gradient: Tvg_Gradient) -> Tvg_Gradient {
    let stop = |offset, [r, g, b, a]: [u8; 4]| Tvg_Color_Stop { offset, r, g, b, a };
    let stops = [
        stop(0.0, [255, 0, 0, 255]),
        stop(0.4, [0, 255, 0, 128]),
        stop(1.0, [0, 0, 255, 255]),
    ];
    tvg_gradient_set_color_stops(gradient, stops.as_ptr(), 3);
    gradient
}

unsafe fn line() -> Tvg_Gradient {
    let gradient = tvg_linear_gradient_new();
    tvg_linear_gradient_set(gradient, 30.0, 20.0, 60.0, 60.0);
    rainbow(gradient)
}

unsafe fn radius() -> Tvg_Gradient {
    let gradient = tvg_radial_gradient_new();
    tvg_radial_gradient_set(gradient, 50.0, 50.0, 30.0, 40.0, 45.0, 5.0);
    rainbow(gradient)
}

const LINE: &str = "g = gradient.linear 30 20 60 60";
const RADIUS: &str = "g = gradient.radial 50 50 30 40 45 5";
const KINDS: [&str; 2] = [LINE, RADIUS];

type Case = (String, String, unsafe fn(Tvg_Paint));

fn cases() -> Vec<Case> {
    let red_square = format!("{SQUARE}\n fill n {RED}");
    let red_star = format!("{STAR}\n fill n {RED}");
    let mut cases: Vec<Case> = vec![
        (
            red_square.clone(),
            format!("clear n\n {STAR}"),
            |shape| unsafe {
                star(shape);
                red(shape);
            },
        ),
        (
            red_star.clone(),
            format!("clear n\n {SQUARE}\n rect n 5 5 30 20 6"),
            |shape| unsafe {
                square(shape);
                tvg_shape_append_rect(shape, 5.0, 5.0, 30.0, 20.0, 6.0, 6.0, true);
                red(shape);
            },
        ),
        (
            red_square.clone(),
            "clear n\n ellipse n 40 50 30 20".into(),
            |shape| unsafe {
                tvg_shape_append_circle(shape, 40.0, 50.0, 30.0, 20.0, true);
                red(shape);
            },
        ),
        (
            red_square.clone(),
            "clear n
            move-to n 10 50
            cubic-to n 10 0 90 0 90 50
            line-to n 50 90
            close n"
                .into(),
            |shape| unsafe {
                tvg_shape_move_to(shape, 10.0, 50.0);
                tvg_shape_cubic_to(shape, 10.0, 0.0, 90.0, 0.0, 90.0, 50.0);
                tvg_shape_line_to(shape, 50.0, 90.0);
                tvg_shape_close(shape);
                red(shape);
            },
        ),
        (
            red_square.clone(),
            "set-path n [1,3,2,0] [10,50,10,0,90,0,90,50,50,90]".into(),
            |shape| unsafe {
                tvg_shape_move_to(shape, 10.0, 50.0);
                tvg_shape_cubic_to(shape, 10.0, 0.0, 90.0, 0.0, 90.0, 50.0);
                tvg_shape_line_to(shape, 50.0, 90.0);
                tvg_shape_close(shape);
                red(shape);
            },
        ),
        (
            red_square.clone(),
            "ellipse n 80 80 15 15".into(),
            |shape| unsafe {
                square(shape);
                tvg_shape_append_circle(shape, 80.0, 80.0, 15.0, 15.0, true);
                red(shape);
            },
        ),
        (red_square.clone(), "clear n".into(), |_| ()),
        (red_square.clone(), "set-path n [] []".into(), |_| ()),
        (
            red_square.clone(),
            "fill n 0x00FF0080".into(),
            |shape| unsafe {
                square(shape);
                tvg_shape_set_fill_color(shape, 0, 255, 0, 128);
            },
        ),
        (
            red_star.clone(),
            "set-fill-rule n 1".into(),
            |shape| unsafe {
                star(shape);
                red(shape);
                tvg_shape_set_fill_rule(shape, Tvg_Fill_Rule_TVG_FILL_RULE_EVEN_ODD);
            },
        ),
        (
            format!("{red_star}\n set-fill-rule n 1"),
            "set-fill-rule n 0".into(),
            |shape| unsafe {
                star(shape);
                red(shape);
            },
        ),
        (
            red_square.clone(),
            "stroke n 8 0x0000FF80".into(),
            |shape| unsafe {
                square(shape);
                red(shape);
                tvg_shape_set_stroke_width(shape, 8.0);
                tvg_shape_set_stroke_color(shape, 0, 0, 255, 128);
            },
        ),
        (
            format!("{red_square}\n stroke n 8 0x0000FF80"),
            "stroke n 3 0x0000FF80".into(),
            |shape| unsafe {
                square(shape);
                red(shape);
                tvg_shape_set_stroke_width(shape, 3.0);
                tvg_shape_set_stroke_color(shape, 0, 0, 255, 128);
            },
        ),
        (
            format!("{red_square}\n stroke n 8 0x0000FF80"),
            "stroke n -2 0x0000FF80".into(),
            |shape| unsafe {
                square(shape);
                red(shape);
            },
        ),
        (
            format!("{red_square}\n stroke n 12 0x0000FF80"),
            "set-stroke-first n 1".into(),
            |shape| unsafe {
                square(shape);
                red(shape);
                tvg_shape_set_stroke_width(shape, 12.0);
                tvg_shape_set_stroke_color(shape, 0, 0, 255, 128);
                tvg_shape_set_paint_order(shape, true);
            },
        ),
        (
            red_square.clone(),
            format!("clear n\n fill n 0x00000000\n {ZIGZAG}"),
            |shape| unsafe {
                zigzag(shape);
            },
        ),
        (
            ZIGZAG.into(),
            "set-stroke-style n 0 0 4".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_cap(shape, Tvg_Stroke_Cap_TVG_STROKE_CAP_BUTT);
                tvg_shape_set_stroke_join(shape, Tvg_Stroke_Join_TVG_STROKE_JOIN_MITER);
            },
        ),
        (
            ZIGZAG.into(),
            "set-stroke-style n 1 1 4".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_cap(shape, Tvg_Stroke_Cap_TVG_STROKE_CAP_ROUND);
                tvg_shape_set_stroke_join(shape, Tvg_Stroke_Join_TVG_STROKE_JOIN_ROUND);
            },
        ),
        (
            format!("{ZIGZAG}\n set-stroke-style n 0 0 4"),
            "set-stroke-style n 0 0 1".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_cap(shape, Tvg_Stroke_Cap_TVG_STROKE_CAP_BUTT);
                tvg_shape_set_stroke_join(shape, Tvg_Stroke_Join_TVG_STROKE_JOIN_MITER);
                tvg_shape_set_stroke_miterlimit(shape, 1.0);
            },
        ),
        (
            format!("{ZIGZAG}\n set-stroke-style n 0 0 4"),
            "set-stroke-style n 2 2 4".into(),
            |shape| unsafe { zigzag(shape) },
        ),
        (
            ZIGZAG.into(),
            "set-dash n [20,6,3] 4".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_dash(shape, [20.0, 6.0, 3.0].as_ptr(), 3, 4.0);
            },
        ),
        (
            format!("{ZIGZAG}\n set-dash n [20,6,3] 4"),
            "set-dash n [20,6,3] 14".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_dash(shape, [20.0, 6.0, 3.0].as_ptr(), 3, 14.0);
            },
        ),
        (
            format!("{ZIGZAG}\n set-dash n [20,6,3] 4"),
            "set-dash n [30,40] 4".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_stroke_dash(shape, [30.0, 40.0].as_ptr(), 2, 4.0);
            },
        ),
        (
            format!("{ZIGZAG}\n set-dash n [20,6,3] 4"),
            "set-dash n [] 0".into(),
            |shape| unsafe {
                zigzag(shape);
            },
        ),
        (
            ZIGZAG.into(),
            "set-trim n 0.2 0.7 1".into(),
            |shape| unsafe {
                zigzag(shape);
                tvg_shape_set_trimpath(shape, 0.2, 0.7, true);
            },
        ),
        (
            red_star.clone(),
            "set-trim n 0.7 0.2 1".into(),
            |shape| unsafe {
                star(shape);
                red(shape);
                tvg_shape_set_trimpath(shape, 0.2, 0.7, true);
            },
        ),
        (
            format!("{SQUARE}\n stroke n 9 {RED}"),
            "set-trim n 0.75 1.25 1".into(),
            |shape| unsafe {
                tvg_shape_move_to(shape, 20.0, 20.0);
                tvg_shape_line_to(shape, 80.0, 20.0);
                tvg_shape_line_to(shape, 80.0, 80.0);
                stroke(shape, 9.0);
            },
        ),
        (
            format!("{ZIGZAG}\n set-trim n 0.2 0.7 1"),
            "set-trim n 0 1 1".into(),
            |shape| unsafe {
                zigzag(shape);
            },
        ),
        (ZIGZAG.into(), "set-trim n 0.5 0.5 1".into(), |_| ()),
        (
            format!("{SQUARE}\n ellipse n 50 50 15 15\n stroke n 4 {RED}\n set-trim n 0 0.5 1"),
            "set-trim n 0 0.5 0".into(),
            |shape| unsafe {
                square(shape);
                tvg_shape_append_circle(shape, 50.0, 50.0, 15.0, 15.0, true);
                stroke(shape, 4.0);
                tvg_shape_set_trimpath(shape, 0.0, 0.5, false);
            },
        ),
    ];

    const FILLED: [unsafe fn(Tvg_Paint); 2] = [
        |shape| unsafe {
            square(shape);
            tvg_shape_set_gradient(shape, line());
        },
        |shape| unsafe {
            square(shape);
            tvg_shape_set_gradient(shape, radius());
        },
    ];
    const STROKED: [unsafe fn(Tvg_Paint); 2] = [
        |shape| unsafe {
            square(shape);
            tvg_shape_set_stroke_width(shape, 20.0);
            tvg_shape_set_stroke_gradient(shape, line());
        },
        |shape| unsafe {
            square(shape);
            tvg_shape_set_stroke_width(shape, 20.0);
            tvg_shape_set_stroke_gradient(shape, radius());
        },
    ];
    for (nth, make) in KINDS.iter().enumerate() {
        let made = format!("{make}\n {RAINBOW}");
        cases.push((
            red_square.clone(),
            format!("{made}\n fill-gradient n g"),
            FILLED[nth],
        ));
        cases.push((
            format!("{SQUARE}\n stroke n 20 {RED}"),
            format!("{made}\n stroke-gradient n 20 g"),
            STROKED[nth],
        ));
        cases.push((
            format!("{SQUARE}\n {made}\n fill-gradient n g"),
            format!("fill n {RED}"),
            |shape| unsafe {
                square(shape);
                red(shape);
            },
        ));
        cases.push((
            format!("{SQUARE}\n {made}\n stroke-gradient n 20 g"),
            format!("stroke n 20 {RED}"),
            |shape| unsafe {
                square(shape);
                stroke(shape, 20.0);
            },
        ));
        for before in KINDS {
            let before =
                format!("{SQUARE}\n {before}\n gradient.set-stops g [0:0xFFFFFFFF,1:0x00FFFF40]");
            cases.push((
                format!("{before}\n fill-gradient n g"),
                format!("gradient.drop g\n {made}\n fill-gradient n g"),
                FILLED[nth],
            ));
            cases.push((
                format!("{before}\n stroke-gradient n 5 g"),
                format!("{made}\n stroke-gradient n 20 g"),
                STROKED[nth],
            ));
        }
    }
    cases.push((
        format!("{SQUARE}\n {LINE}\n gradient.set-stops g [0:0xFFFFFFFF]\n fill-gradient n g"),
        "gradient.set-stops g [-3:0xFF0000FF,0.4:0x00FF0080,0.2:0x00FF0080,9:0x0000FFFF]
        fill-gradient n g"
            .into(),
        FILLED[0],
    ));

    cases
}

#[test]
fn a_script_draws_what_thorvg_does() {
    for (before, change, make) in cases() {
        let direct = direct(make);
        let (drawn, _) = scripted(&[&before, &change]);
        let differ = drawn.iter().zip(&direct).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "{before}\n--- then\n{change}");
        let (drawn, _) = scripted(&[&format!("{before}\n{change}")]);
        assert!(drawn == direct, "{before}\n--- at once\n{change}");
        assert!(scripted(&[&before]).0 != direct, "{change}: no change");
    }
}

#[test]
fn a_shape_has_its_own_of_a_gradient() {
    let filled =
        format!("{SQUARE}\n {LINE}\n {RAINBOW}\n fill-gradient n g\n stroke-gradient n 3 g");
    let drawn = scripted(&[&filled]).0;
    for change in [
        "gradient.drop g",
        "gradient.set-stops g [0:0xFFFFFFFF]",
        "gradient.drop g\n g = gradient.radial 0 0 9 0 0 0\n gradient.set-stops g [0:0xFFFFFFFF]",
    ] {
        assert!(
            scripted(&[&filled, change]) == (drawn.clone(), false),
            "{change}"
        );
    }
}

#[test]
fn a_wrong_call_to_a_shape_is_refused() {
    let many: Vec<_> = (0..17).map(|nth| format!("0.{nth:02}:0")).collect();
    let many = format!("gradient.set-stops g [{}]", many.join(","));
    for (call, why) in [
        ("line-to n 1 1", "start with a move"),
        ("cubic-to n 1 1 1 1 1 1", "start with a move"),
        ("close n", "start with a move"),
        ("set-path n [2] [1,1]", "start with a move"),
        ("set-path n [0] []", "start with a move"),
        ("move-to n 1 1\n close n\n close n", "start with a move"),
        (
            "move-to n 1 1\n close n\n line-to n 2 2",
            "start with a move",
        ),
        ("rect n 0 0 1 1 0\n close n", "start with a move"),
        ("ellipse n 0 0 1 1\n line-to n 1 1", "start with a move"),
        ("set-path n [1,2,0,0] [1,1,2,2]", "start with a move"),
        ("set-path n [1,0,2] [1,1,2,2]", "start with a move"),
        (
            "set-path n [1,2,0] [1,1,2,2]\n line-to n 1 1",
            "start with a move",
        ),
        (
            "rect n 0 0 1 1 0\n clear n\n line-to n 1 1",
            "start with a move",
        ),
        (
            "set-path n [1] [1,1]\n set-path n [] []\n close n",
            "start with a move",
        ),
        ("move-to n 1 nan", "not finite"),
        ("move-to n 1.1e5 1", "a hundred thousand"),
        ("ellipse n 1 1 inf 1", "not finite"),
        ("set-path n [1,2] [1,1,-1.1e5,1]", "a hundred thousand"),
        ("stroke n nan 0", "not finite"),
        ("stroke n 1.1e5 0", "a hundred thousand"),
        ("node.set-position n 0 1.1e6", "a million"),
        ("node.set-transform n 1 0 0 -2e6 0 0", "a million"),
        ("set-dash n [1,-inf] 0", "not finite"),
        ("set-dash n [1] nan", "not finite"),
        ("set-trim n 0 inf 1", "not finite"),
        ("set-stroke-style n 0 0 nan", "not finite"),
        ("set-stroke-style n 3 0 4", "a choice"),
        ("set-stroke-style n 0 3 4", "a choice"),
        ("set-stroke-style n -1 0 4", "a choice"),
        ("set-fill-rule n 2", "a choice"),
        ("gradient.set-stops g [0:0,nan:0]", "not finite"),
        (&*many, "more colours than"),
        ("fill-gradient n g", "without colours"),
        ("stroke-gradient n 1 g", "without colours"),
        ("h = gradient.linear 0 0 inf 0", "not finite"),
        ("h = gradient.radial 0 0 nan 0 0 0", "not finite"),
        ("fill-gradient n n", "a node where a gradient"),
        ("fill-gradient g g", "no more"),
        ("rect g 0 0 1 1 0", "no more"),
        ("node.set-position g 0 0", "no more"),
        ("node.add n g", "no more"),
        ("node.drop g", "no more"),
        ("gradient.drop n", "a node where a gradient"),
        ("gradient.drop g\n gradient.drop g", "no more"),
        ("gradient.drop g\n fill-gradient n g", "no more"),
        ("h = node.new 0\n fill h 0", "not a shape"),
        ("h = node.new 0\n set-dash h [1] 0", "not a shape"),
        ("h = node.new 1\n node.drop h\n stroke h 1 0", "no more"),
        (
            "move-to n 0 0\n line-to n 1e5 0\n set-dash n [1] 0",
            "more dashes",
        ),
        (
            "set-dash n [1] 0\n move-to n 0 0\n cubic-to n 0 1e5 0 0 1e5 0",
            "more dashes",
        ),
        (
            "rect n 0 0 9 9 0\n set-dash n [0.001,0.00001] 0",
            "more dashes",
        ),
        (
            "move-to n 0 0\n line-to n 1000 0\n set-dash n [1] 0\n stroke n 1e5 0",
            "more dashes",
        ),
    ] {
        let wasm = script(&["g = gradient.linear 0 0 1 1", call]);
        let _player = player();
        let mut script = Script::load(&wasm, [1.0, 1.0], Assets::default()).unwrap();
        script.update(0.0).unwrap();
        match script.update(0.0) {
            Err(ScriptError::Refused(is)) => assert!(is.contains(why), "{call}: {is}"),
            ran => panic!("{call}: {ran:?}"),
        }
    }
}

#[test]
fn a_stroke_has_as_many_dashes_as_it_is_said() {
    let _player = player();
    for (width, len, is_drawn) in [
        (1, 32_700, true),
        (1, 32_800, false),
        (32, 16_300, true),
        (32, 16_500, false),
    ] {
        let line = format!(
            "move-to n -9e4 9e4\n line-to n {} 9e4\n set-dash n [0.25,0.75] 0\n stroke n {width} 0",
            len - 90_000
        );
        let mut script = Script::load(&script(&[&line]), [1.0, 1.0], Assets::default()).unwrap();
        let ran = script.update(0.0);
        assert_eq!(ran.is_ok(), is_drawn, "{width} {len}: {ran:?}");
    }
}

#[test]
fn dashes_are_counted_when_the_path_is_another() {
    let _player = player();
    let long = "clear n\n move-to n 0 0\n line-to n 1e5 0";
    let wasm = script(&[
        "rect n 0 0 9 9 0\n set-dash n [1] 0",
        "",
        "set-dash n [] 0",
        long,
        "clear n\n set-dash n [1] 0",
        long,
    ]);
    let mut script = Script::load(&wasm, [1.0, 1.0], Assets::default()).unwrap();
    for _ in 0..5 {
        script.update(0.0).unwrap();
    }
    assert!(matches!(script.update(0.0), Err(ScriptError::Refused(_))));
}

pub(super) fn direct_scene(make: unsafe fn(Tvg_Paint)) -> Vec<u32> {
    let _player = player();
    let mut pixels = vec![0_u32; (SIDE * SIDE) as usize];
    unsafe {
        let canvas = tvg_swcanvas_create(Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
        let abgr = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
        tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), SIDE, SIDE, SIDE, abgr);
        let scene = tvg_scene_new();
        make(scene);
        tvg_canvas_add(canvas, scene);
        tvg_canvas_update(canvas);
        tvg_canvas_draw(canvas, true);
        tvg_canvas_sync(canvas);
        tvg_canvas_destroy(canvas);
    }
    pixels
}

pub(super) unsafe fn rect(x: f32, y: f32, w: f32, h: f32, [r, g, b, a]: [u8; 4]) -> Tvg_Paint {
    let shape = tvg_shape_new();
    tvg_shape_append_rect(shape, x, y, w, h, 0.0, 0.0, true);
    tvg_shape_set_fill_color(shape, r, g, b, a);
    shape
}

pub(super) unsafe fn circle(cx: f32, cy: f32, r: f32, [red, g, b, a]: [u8; 4]) -> Tvg_Paint {
    let shape = tvg_shape_new();
    tvg_shape_append_circle(shape, cx, cy, r, r, true);
    tvg_shape_set_fill_color(shape, red, g, b, a);
    shape
}

pub(super) unsafe fn placed(paint: Tvg_Paint, [a, b, c, d, x, y]: [f32; 6]) -> Tvg_Paint {
    let matrix = Tvg_Matrix {
        e11: a,
        e12: c,
        e13: x,
        e21: b,
        e22: d,
        e23: y,
        e31: 0.0,
        e32: 0.0,
        e33: 1.0,
    };
    tvg_paint_set_transform(paint, &matrix);
    paint
}

pub(super) unsafe fn group(of: &[Tvg_Paint]) -> Tvg_Paint {
    let scene = tvg_scene_new();
    for paint in of {
        tvg_scene_add(scene, *paint);
    }
    scene
}

pub(super) const FULL_RED: [u8; 4] = [255, 0, 0, 255];
pub(super) const FULL_BLUE: [u8; 4] = [0, 0, 255, 255];
pub(super) const FULL_GREEN: [u8; 4] = [0, 255, 0, 255];

const SQUARES: &str = "rect n 10 10 50 50 0
    fill n 0xFF0000FF
    m = node.new 1
    rect m 40 40 50 50 0
    fill m 0x0000FFFF
    r = root
    node.add r m";
pub(super) const DOT: &str = "c = node.new 1
    ellipse c 40 40 20 20
    fill c 0xFFFFFFFF";
pub(super) const GROUP: &str = "g = node.new 0
    p = node.new 1
    rect p 10 10 50 50 0
    fill p 0xFF0000FF
    q = node.new 1
    rect q 40 40 50 50 0
    fill q 0x0000FFFF
    node.add g p
    node.add g q
    r = root
    node.add r g";

const ELSEWHERE: &str = "g = node.new 0
    node.set-position g 20 10
    h = node.new 1
    rect h 0 0 5 5 0
    fill h 0x00FF00FF
    node.add g h
    node.add r g";

const CHAIN: &str = "k = node.new 1
    ellipse k 50 50 25 25
    fill k 0xFFFFFFFF
    node.set-mask c 1 k 0";

type Composed = (&'static str, Vec<String>, unsafe fn(Tvg_Paint));

unsafe fn two(scene: Tvg_Paint, first: Tvg_Paint, second: Tvg_Paint) {
    tvg_scene_add(scene, first);
    tvg_scene_add(scene, second);
}

unsafe fn red_square() -> Tvg_Paint {
    rect(10.0, 10.0, 50.0, 50.0, FULL_RED)
}

unsafe fn blue_square() -> Tvg_Paint {
    rect(40.0, 40.0, 50.0, 50.0, FULL_BLUE)
}

unsafe fn dot() -> Tvg_Paint {
    circle(40.0, 40.0, 20.0, [255; 4])
}

unsafe fn both() -> Tvg_Paint {
    group(&[red_square(), blue_square()])
}

fn composed() -> Vec<Composed> {
    let frames = |frames: &[&str]| frames.iter().map(|&frame| frame.to_owned()).collect();
    let after = |first: &str, then: &[&str]| -> Vec<String> {
        std::iter::once(first)
            .chain(then.iter().copied())
            .map(str::to_owned)
            .collect()
    };
    let with_dot = |first: &str| format!("{first}\n {DOT}");

    vec![
        (
            "rotation about a pivot, with a scale and a place",
            frames(&[
                SQUARES,
                "node.set-rotation n 0.5",
                "node.set-pivot n 35 35
                node.set-scale n 1.5 0.5
                node.set-position n 10 5",
            ]),
            |scene| unsafe {
                let (sin, cos) = 0.5_f32.sin_cos();
                let (a, b) = (cos * 1.5, sin * 1.5);
                let (c, d) = (-sin * 0.5, cos * 0.5);
                let x = 10.0 + 35.0 - a * 35.0 - c * 35.0;
                let y = 5.0 + 35.0 - b * 35.0 - d * 35.0;
                let n = placed(red_square(), [a, b, c, d, x, y]);
                two(scene, n, blue_square());
            },
        ),
        (
            "a part after a matrix takes the place of all of it",
            frames(&[
                SQUARES,
                "node.set-transform n 2 0 0 2 30 30",
                "node.set-scale n 0.5 1",
            ]),
            |scene| unsafe {
                let n = placed(red_square(), [0.5, 0.0, 0.0, 1.0, 0.0, 0.0]);
                two(scene, n, blue_square());
            },
        ),
        (
            "opacity",
            frames(&[SQUARES, "node.set-opacity m 0.5"]),
            |scene| unsafe {
                let m = blue_square();
                tvg_paint_set_opacity(m, 128);
                two(scene, red_square(), m);
            },
        ),
        (
            "opacity past its ends",
            frames(&[
                SQUARES,
                "node.set-opacity m 0.5\n node.set-opacity n -3",
                "node.set-opacity m 7",
            ]),
            |scene| unsafe { two(scene, group(&[]), blue_square()) },
        ),
        (
            "opacity of a group is of what it comes to",
            frames(&[GROUP, "node.set-opacity g 0.5"]),
            |scene| unsafe {
                let g = both();
                tvg_paint_set_opacity(g, 128);
                tvg_scene_add(scene, g);
            },
        ),
        (
            "hidden",
            frames(&[SQUARES, "node.set-visible m 0"]),
            |scene| unsafe { two(scene, red_square(), group(&[])) },
        ),
        (
            "hidden and shown again",
            frames(&[SQUARES, "node.set-visible m 0", "node.set-visible m 1"]),
            |scene| unsafe { two(scene, red_square(), blue_square()) },
        ),
        (
            "blend",
            frames(&[SQUARES, "node.set-blend m 16"]),
            |scene| unsafe {
                let m = blue_square();
                tvg_paint_set_blend_method(m, Tvg_Blend_Method_TVG_BLEND_METHOD_ADD);
                two(scene, red_square(), m);
            },
        ),
        (
            "blend taken back",
            frames(&[SQUARES, "node.set-blend m 16", "node.set-blend m 0"]),
            |scene| unsafe { two(scene, red_square(), blue_square()) },
        ),
        (
            "inserted before",
            frames(&[SQUARES, "node.insert-before r m n"]),
            |scene| unsafe { two(scene, blue_square(), red_square()) },
        ),
        (
            "added again, a node is drawn last",
            frames(&[SQUARES, "node.add r n"]),
            |scene| unsafe { two(scene, blue_square(), red_square()) },
        ),
        (
            "inserted from elsewhere, between two",
            frames(&[
                GROUP,
                "rect n 30 30 40 40 0
                fill n 0x00FF00FF
                node.insert-before g n q",
            ]),
            |scene| unsafe {
                let n = rect(30.0, 30.0, 40.0, 40.0, FULL_GREEN);
                tvg_scene_add(scene, group(&[red_square(), n, blue_square()]));
            },
        ),
        (
            "a clip on a shape that stays as it was",
            after(&with_dot(SQUARES), &["node.set-clip n 1 c"]),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, dot());
                two(scene, n, blue_square());
            },
        ),
        (
            "a clip that moves alone",
            after(
                &with_dot(SQUARES),
                &["node.set-clip n 1 c", "node.set-position c -20 -10"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, placed(dot(), [1.0, 0.0, 0.0, 1.0, -20.0, -10.0]));
                two(scene, n, blue_square());
            },
        ),
        (
            "a clip whose path changes alone",
            after(
                &with_dot(SQUARES),
                &["node.set-clip n 1 c", "clear c\n rect c 0 0 30 30 0"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, rect(0.0, 0.0, 30.0, 30.0, [255; 4]));
                two(scene, n, blue_square());
            },
        ),
        (
            "a clip of a group, a rectangle, that moves alone",
            after(
                &format!("{GROUP}\n c = node.new 1\n rect c 0 0 30 30 0"),
                &["node.set-clip g 1 c", "node.set-position c 25 25"],
            ),
            |scene| unsafe {
                let g = both();
                let clip = rect(0.0, 0.0, 30.0, 30.0, [255; 4]);
                tvg_paint_set_clip(g, placed(clip, [1.0, 0.0, 0.0, 1.0, 25.0, 25.0]));
                tvg_scene_add(scene, g);
            },
        ),
        (
            "a clip of a group, taken",
            after(
                &with_dot(GROUP),
                &["node.set-clip g 1 c", "node.set-clip g 0 0"],
            ),
            |scene| unsafe {
                tvg_scene_add(scene, both());
            },
        ),
        (
            "a clip of a shape, taken by being added",
            after(&with_dot(SQUARES), &["node.set-clip n 1 c", "node.add r c"]),
            |scene| unsafe {
                two(scene, red_square(), blue_square());
                tvg_scene_add(scene, dot());
            },
        ),
        (
            "a clip stays where it is as the node moves",
            after(
                &with_dot(SQUARES),
                &["node.set-clip n 1 c", "node.set-position n 15 15"],
            ),
            |scene| unsafe {
                let n = placed(red_square(), [1.0, 0.0, 0.0, 1.0, 15.0, 15.0]);
                tvg_paint_set_clip(n, dot());
                two(scene, n, blue_square());
            },
        ),
        (
            "a clip of another node, given to this one",
            after(
                &with_dot(SQUARES),
                &["node.set-clip n 1 c", "node.set-clip m 1 c"],
            ),
            |scene| unsafe {
                let m = blue_square();
                tvg_paint_set_clip(m, dot());
                two(scene, red_square(), m);
            },
        ),
        (
            "a clip that is dropped is kept by its node",
            after(&with_dot(SQUARES), &["node.set-clip n 1 c\n node.drop c"]),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, dot());
                two(scene, n, blue_square());
            },
        ),
        (
            "a mask on a shape that stays as it was",
            after(&with_dot(SQUARES), &["node.set-mask n 1 c 0"]),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_mask_method(n, dot(), Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                two(scene, n, blue_square());
            },
        ),
        (
            "another way to mask",
            after(
                &with_dot(SQUARES),
                &["node.set-mask n 1 c 0", "node.set-mask n 1 c 1"],
            ),
            |scene| unsafe {
                let n = red_square();
                let inverse = Tvg_Mask_Method_TVG_MASK_METHOD_INVERSE_ALPHA;
                tvg_paint_set_mask_method(n, dot(), inverse);
                two(scene, n, blue_square());
            },
        ),
        (
            "what is in a mask moves alone",
            after(
                &format!("{}\n k = node.new 0\n node.add k c", with_dot(SQUARES)),
                &["node.set-mask n 1 k 0", "node.set-position c -10 0"],
            ),
            |scene| unsafe {
                let n = red_square();
                let mask = group(&[placed(dot(), [1.0, 0.0, 0.0, 1.0, -10.0, 0.0])]);
                tvg_paint_set_mask_method(n, mask, Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                two(scene, n, blue_square());
            },
        ),
        (
            "a mask of a group, that fades alone",
            after(
                &with_dot(GROUP),
                &["node.set-mask g 1 c 0", "node.set-opacity c 0.5"],
            ),
            |scene| unsafe {
                let (g, mask) = (both(), dot());
                tvg_paint_set_opacity(mask, 128);
                tvg_paint_set_mask_method(g, mask, Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                tvg_scene_add(scene, g);
            },
        ),
        (
            "a mask taken",
            after(
                &with_dot(SQUARES),
                &["node.set-mask n 1 c 0", "node.set-mask n 0 0 0"],
            ),
            |scene| unsafe { two(scene, red_square(), blue_square()) },
        ),
        (
            "a clip and a mask, and then the clip alone",
            after(
                &format!(
                    "{}\n k = node.new 1\n rect k 0 0 40 90 0",
                    with_dot(SQUARES)
                ),
                &[
                    "node.set-mask n 1 c 0\n node.set-clip n 1 k",
                    "node.set-mask n 0 0 0",
                ],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, rect(0.0, 0.0, 40.0, 90.0, [255; 4]));
                two(scene, n, blue_square());
            },
        ),
        (
            "a clip that was a mask",
            after(
                &with_dot(SQUARES),
                &["node.set-mask n 1 c 1", "node.set-clip n 1 c"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, dot());
                two(scene, n, blue_square());
            },
        ),
        (
            "nodes go over each other also in a group with a mask",
            after(
                &with_dot(GROUP),
                &["node.set-mask g 1 c 0", "node.insert-before g q p"],
            ),
            |scene| unsafe {
                let g = group(&[blue_square(), red_square()]);
                tvg_paint_set_mask_method(g, dot(), Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                tvg_scene_add(scene, g);
            },
        ),
        (
            "a node with a mask goes to a group that is elsewhere",
            after(
                &format!("{}\n {ELSEWHERE}", with_dot(SQUARES)),
                &["node.set-mask n 1 c 0", "node.add g n"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_mask_method(n, dot(), Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                let g = group(&[rect(0.0, 0.0, 5.0, 5.0, FULL_GREEN), n]);
                two(
                    scene,
                    blue_square(),
                    placed(g, [1.0, 0.0, 0.0, 1.0, 20.0, 10.0]),
                );
            },
        ),
        (
            "a node with a clip goes there, before another",
            after(
                &format!("{}\n {ELSEWHERE}", with_dot(SQUARES)),
                &["node.set-clip n 1 c", "node.insert-before g n h"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, dot());
                let g = group(&[n, rect(0.0, 0.0, 5.0, 5.0, FULL_GREEN)]);
                two(
                    scene,
                    blue_square(),
                    placed(g, [1.0, 0.0, 0.0, 1.0, 20.0, 10.0]),
                );
            },
        ),
        (
            "a node goes there with a mask that has one too",
            after(
                &format!("{}\n {ELSEWHERE}", with_dot(SQUARES)),
                &[
                    "k = node.new 1
                    ellipse k 50 50 15 15
                    fill k 0xFFFFFFFF
                    node.set-mask c 1 k 0
                    node.set-mask n 1 c 0",
                    "node.add g n",
                ],
            ),
            |scene| unsafe {
                let (n, mask) = (red_square(), dot());
                let of_mask = circle(50.0, 50.0, 15.0, [255; 4]);
                tvg_paint_set_mask_method(mask, of_mask, Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                tvg_paint_set_mask_method(n, mask, Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                let g = group(&[rect(0.0, 0.0, 5.0, 5.0, FULL_GREEN), n]);
                two(
                    scene,
                    blue_square(),
                    placed(g, [1.0, 0.0, 0.0, 1.0, 20.0, 10.0]),
                );
            },
        ),
        (
            "a copy of what was moved and not drawn yet",
            frames(&[
                "rect n 0 0 20 20 0
                fill n 0xFF0000FF",
                "node.set-position n 10 10
                k = node.duplicate n
                r = root
                node.add r k
                node.set-position n 50 50",
            ]),
            |scene| unsafe {
                let at = |x, y| [1.0, 0.0, 0.0, 1.0, x, y];
                let n = placed(rect(0.0, 0.0, 20.0, 20.0, FULL_RED), at(50.0, 50.0));
                let k = placed(rect(0.0, 0.0, 20.0, 20.0, FULL_RED), at(10.0, 10.0));
                two(scene, n, k);
            },
        ),
        (
            "a copy of a group with all it has, and in its order",
            after(
                &with_dot(GROUP),
                &[
                    "node.set-mask g 1 c 0
                    node.set-opacity g 0.5
                    d = node.new 1
                    rect d 30 0 60 100 0
                    node.set-clip q 1 d
                    node.set-visible q 1
                    node.set-blend q 2
                    k = node.duplicate g
                    node.set-visible g 0
                    node.add r k",
                    "clear c",
                ],
            ),
            |scene| unsafe {
                let q = blue_square();
                tvg_paint_set_clip(q, rect(30.0, 0.0, 60.0, 100.0, [255; 4]));
                tvg_paint_set_blend_method(q, Tvg_Blend_Method_TVG_BLEND_METHOD_SCREEN);
                let g = group(&[red_square(), q]);
                tvg_paint_set_mask_method(g, dot(), Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA);
                tvg_paint_set_opacity(g, 128);
                tvg_scene_add(scene, g);
            },
        ),
        (
            "the node a copy was made of keeps its clip",
            after(
                &with_dot(SQUARES),
                &["node.set-clip n 1 c", "k = node.duplicate n\n node.drop k"],
            ),
            |scene| unsafe {
                let n = red_square();
                tvg_paint_set_clip(n, dot());
                two(scene, n, blue_square());
            },
        ),
        (
            "a copy outlives what it was made of",
            after(
                GROUP,
                &["k = node.duplicate g
                node.add r k
                node.detach g
                node.drop g
                node.drop p
                node.drop q
                node.drop k"],
            ),
            |scene| unsafe {
                tvg_scene_add(scene, both());
            },
        ),
    ]
}

#[test]
fn a_scene_is_composed_as_thorvg_does() {
    for (what, frames, make) in composed() {
        let frames: Vec<_> = frames.iter().map(String::as_str).collect();
        let (pixels, is_drawn) = scripted(&frames);
        assert!(is_drawn, "{what}: not drawn anew");
        let expected = direct_scene(make);
        let wrong = pixels.iter().zip(&expected).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{what}");
        let (before, _) = scripted(&frames[..frames.len() - 1]);
        let is_same = ["keeps its clip", "outlives", "with all it has"]
            .iter()
            .any(|same| what.contains(same));
        assert!(is_same || before != pixels, "{what}: as it was");
    }
}

#[test]
fn all_nodes_fit_a_canvas_of_another_size() {
    let drawn = |frames: &[&str], first: u32, then: u32| {
        let mut player = player();
        let abgr = ColorSpace::ABGR8888;
        player.set_sw_target(first, first, abgr).unwrap();
        let wasm = script(frames);
        player.load_script_data(&wasm, 100.0, 100.0).unwrap();
        for frame in 0..frames.len() {
            if frame == 2 {
                player.set_sw_target(then, then, abgr).unwrap();
            }
            player.tick(10.0).unwrap();
            assert_eq!(player.script_error(), None);
        }
        player.pixels().to_vec()
    };
    let none = "node.set-visible m 1";
    let mut cases = vec![
        [SQUARES.to_owned(), none.to_owned(), none.to_owned()],
        [
            format!("{SQUARES}\n {DOT}\n {CHAIN}\n node.set-mask n 1 c 0"),
            "node.set-mask n 0 0 0".to_owned(),
            "node.set-mask n 1 c 0".to_owned(),
        ],
    ];
    for cover in ["node.set-mask n 1 c 0", "node.set-clip n 1 c", CHAIN] {
        for back in ["node.add r n", "node.insert-before r n m"] {
            let first = format!("{SQUARES}\n {DOT}\n node.set-mask n 1 c 0\n {cover}");
            cases.push([first, "node.detach n".to_owned(), back.to_owned()]);
        }
    }
    for [first, out, back] in &cases {
        for (before, now) in [(100, 45), (45, 100)] {
            let frames = [first, out, none, back];
            let wanted = drawn(&frames, now, now);
            let wrong = drawn(&frames, before, now)
                .iter()
                .zip(&wanted)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(wrong, 0, "{out}, {back}, from {before} to {now}");
        }
    }
}

#[test]
fn a_wrong_call_to_a_node_is_refused() {
    let first = format!("{GROUP}\n {DOT}");
    for (calls, why) in [
        ("node.set-rotation n nan", "a number that is not finite"),
        (
            "node.set-scale n 1 inf",
            "a place that is not finite, or past a million",
        ),
        (
            "node.set-pivot n 2000000 0",
            "a place that is not finite, or past a million",
        ),
        ("node.set-opacity n nan", "a number that is not finite"),
        ("node.set-blend n 17", "a choice there is not"),
        ("node.set-mask n 1 c 10", "a choice there is not"),
        ("node.set-clip n 1 g", "a clip that is not a shape"),
        ("node.set-clip n 1 n", "a node added under itself"),
        ("node.set-mask p 1 g 0", "a node added under itself"),
        (
            "node.set-mask g 1 c 0\n k = node.new 0\n node.set-mask c 1 k 0\n node.add k g",
            "a node added under itself",
        ),
        ("node.set-mask g 1 r 0", "the root added to a node"),
        (
            "node.insert-before g n r",
            "a node to insert before one that is not there",
        ),
        (
            "node.insert-before g n n",
            "a node to insert before one that is not there",
        ),
        (
            "node.set-clip g 1 c\n node.insert-before g n c",
            "a node to insert before one that is not there",
        ),
        ("node.insert-before g g p", "a node added under itself"),
        ("node.add p c", "a node added to one that is not a group"),
        ("node.set-clip n 1 99", "a node that is no more"),
        ("k = node.duplicate 99", "a node that is no more"),
    ] {
        let mut player = player();
        let wasm = script(&[&first, calls]);
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(10.0).unwrap();
        assert_eq!(player.script_error(), None);
        player.tick(10.0).unwrap();
        let refused = Some(&ScriptError::Refused(why));
        assert_eq!(player.script_error(), refused, "{calls}");
    }
}

fn looping(update: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.detach" (func $detach (param i32)))
        (import "dotlottie:script/scene@0.1.0" "[resource-drop]node" (func $drop (param i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.duplicate" (func $copy (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.set-clip" (func $clip (param i32 i32 i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.set-mask" (func $mask (param i32 i32 i32 i32)))
        (import "dotlottie:script/shape@0.1.0" "rect" (func $rect (param i32 f32 f32 f32 f32 f32)))
        (import "dotlottie:script/shape@0.1.0" "set-path" (func $path (param i32 i32 i32 i32 i32)))
        (memory (export "memory") 20)
        (global $n (mut i32) (i32.const 0))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (global.set $n (call $new (i32.const 1)))
            (call $rect (global.get $n) (f32.const 0) (f32.const 0) (f32.const 9) (f32.const 9) (f32.const 0))
            (call $add (i32.const 1) (global.get $n)))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $a i32) (local $b i32) (local $k i32)
            {update}))"#
    );
    wat::parse_str(&text).unwrap_or_else(|error| panic!("{error}"))
}

fn repeat(count: u32, body: &str) -> String {
    format!(
        "(local.set $k (i32.const 0))
        (loop $go {body}
            (local.set $k (i32.add (local.get $k) (i32.const 1)))
            (br_if $go (i32.lt_u (local.get $k) (i32.const {count}))))"
    )
}

#[test]
fn nodes_are_under_each_other_only_so_deep() {
    let down = "(local.set $b (call $new (i32.const 0)))
        (call $add (local.get $a) (local.get $b)) (local.set $a (local.get $b))";
    let clips = "(local.set $b (call $new (i32.const 1)))
        (call $clip (local.get $a) (i32.const 1) (local.get $b)) (local.set $a (local.get $b))";
    let masks = "(local.set $b (call $new (i32.const 0)))
        (call $mask (local.get $a) (i32.const 1) (local.get $b) (i32.const 0))
        (local.set $a (local.get $b))";
    let up = "(local.set $b (call $new (i32.const 0)))
        (call $add (local.get $b) (local.get $a)) (local.set $a (local.get $b))";
    let root = "(local.set $a (i32.const 1))";
    let shape = "(local.set $a (global.get $n))";
    let last = "(call $add (i32.const 1) (local.get $a))";
    for (what, first, step, most, then) in [
        ("groups", root, down, 255, ""),
        ("clips", shape, clips, 254, ""),
        ("masks", shape, masks, 254, ""),
        ("groups, from below", shape, up, 254, last),
    ] {
        for (count, is_deep) in [(most, false), (most + 1, true)] {
            let wasm = looping(&format!("{first} {} {then}", repeat(count, step)));
            let run = move || {
                let mut player = player();
                player
                    .load_script_data(&wasm, SIDE as f32, SIDE as f32)
                    .unwrap();
                player.tick(10.0).unwrap();
                player.script_error().cloned()
            };
            let thread = std::thread::Builder::new().stack_size(512 << 10);
            let error = thread.spawn(run).unwrap().join().unwrap();
            let refused = is_deep.then_some(ScriptError::Refused("a node more than 256 deep"));
            assert_eq!(error, refused, "{what}: {count}");
        }
    }
}

#[test]
fn a_script_has_the_player_do_only_so_much() {
    let verbs = format!(
        "(memory.fill (i32.const 0) (i32.const 2) (i32.const 100000))
        (i32.store8 (i32.const 0) (i32.const 1))
        (call $path (global.get $n) (i32.const 0) (i32.const 100000)
            (i32.const 131072) (i32.const 200000))
        {}",
        repeat(1_000_000, "(call $drop (call $copy (global.get $n)))")
    );
    let doubled = format!(
        "(local.set $a (call $new (i32.const 0))) {}",
        repeat(
            40,
            "(local.set $b (call $new (i32.const 0)))
            (call $add (local.get $b) (call $copy (local.get $a)))
            (call $add (local.get $b) (call $copy (local.get $a)))
            (local.set $a (local.get $b))"
        )
    );
    let taken = format!(
        "{} {}",
        repeat(
            60_000,
            "(call $add (i32.const 1) (call $new (i32.const 0)))"
        ),
        repeat(
            1_000_000,
            "(local.set $a (call $new (i32.const 0)))
            (call $add (i32.const 1) (local.get $a))
            (call $detach (local.get $a)) (call $drop (local.get $a))"
        )
    );
    for (what, body) in [
        ("a path", verbs),
        ("doubled", doubled),
        ("taken out", taken),
    ] {
        let mut player = player();
        let wasm = looping(&body);
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(10.0).unwrap();
        let error = player
            .script_error()
            .unwrap_or_else(|| panic!("{what} ended"));
        assert!(
            matches!(error, ScriptError::Refused(why) if why.contains("more work") || why.contains("more nodes")),
            "{what}: {error}"
        );
    }
}

#[test]
fn a_script_is_answered() {
    let first = "rect n 0 0 20 10 0
        fill n 0xFF0000FF
        node.set-position n 30 40
        m = node.new 1
        r = root
        node.add r m
        rect m 0 0 9 9 0
        fill m 0x0000FFFF
        in = node.contains n 35 45
        out = node.contains n 35 55
        pick 35 45 512
        is-top = load 512
        top = load 516
        pick 35 45 520
        pick 80 80 520
        is-any = load 520
        node.set-visible m is-any
        node.set-visible n is-top";
    let (pixels, _) = scripted(&[first]);
    let expected = direct_scene(|scene| unsafe {
        tvg_scene_add(scene, rect(30.0, 40.0, 20.0, 10.0, FULL_RED));
    });
    assert!(pixels == expected);
    let then = "node.set-position top 60 60
        node.set-visible n out
        node.set-visible top in";
    let (pixels, _) = scripted(&[first, then]);
    let expected = direct_scene(|scene| unsafe {
        tvg_scene_add(scene, rect(60.0, 60.0, 20.0, 10.0, FULL_RED));
    });
    assert!(pixels == expected);
}

#[test]
fn an_answer_is_written_where_it_goes() {
    const LAST: u32 = 65536 - 20;

    for (at, is_there) in [
        (1024, true),
        (LAST, true),
        (LAST + 4, false),
        (LAST + 20, false),
        (u32::MAX - 19, false),
        (u32::MAX - 262_143, false),
    ] {
        let at = at as i32;
        let text = format!(
            r#"(module
            (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
            (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
            (import "dotlottie:script/scene@0.1.0" "[method]node.set-position" (func $move (param i32 f32 f32)))
            (import "dotlottie:script/scene@0.1.0" "[method]node.bounds" (func $bounds (param i32 i32)))
            (import "dotlottie:script/shape@0.1.0" "rect" (func $rect (param i32 f32 f32 f32 f32 f32)))
            (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
            (memory (export "memory") 1)
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
                (local $n i32) (local $m i32)
                (local.set $n (call $new (i32.const 1)))
                (local.set $m (call $new (i32.const 1)))
                (i64.store (i32.const 512) (i64.const -1))
                (call $bounds (local.get $n) (i32.const 512))
                (if (i32.load8_u (i32.const 512)) (then unreachable))
                (if (i32.ne (i32.load (i32.const 532)) (i32.const 0)) (then unreachable))
                (call $rect (local.get $n) (f32.const 1) (f32.const 2) (f32.const 30) (f32.const 20) (f32.const 0))
                (call $move (local.get $n) (f32.const 10) (f32.const 11))
                (call $bounds (local.get $n) (i32.const {at}))
                (if (i32.ne (i32.load8_u (i32.const {at})) (i32.const 1)) (then unreachable))
                (call $rect (local.get $m)
                    (f32.load offset=4 (i32.const {at})) (f32.load offset=8 (i32.const {at}))
                    (f32.load offset=12 (i32.const {at})) (f32.load offset=16 (i32.const {at}))
                    (f32.const 0))
                (call $fill (local.get $m) (i32.const 0xFF0000FF))
                (call $add (i32.const 1) (local.get $m))))"#
        );
        let mut player = player();
        let wasm = wat::parse_str(&text).unwrap();
        player
            .load_script_data(&wasm, SIDE as f32, SIDE as f32)
            .unwrap();
        player.tick(10.0).unwrap();
        if is_there {
            assert_eq!(player.script_error(), None, "{at}");
            let expected = direct_scene(|scene| unsafe {
                tvg_scene_add(scene, rect(11.0, 13.0, 30.0, 20.0, FULL_RED));
            });
            assert!(player.pixels() == expected, "{at}");
        } else {
            let error = player.script_error();
            assert!(
                matches!(error, Some(ScriptError::Trap(_))),
                "{at}: {error:?}"
            );
        }
    }
}

#[test]
fn an_empty_shape_can_clip() {
    let square = "rect n 0 0 20 10 0
        fill n 0xFF0000FF";
    let grouped = format!(
        "{square}
        g = node.new 0
        r = root
        node.add r g
        node.add g n
        m = node.new 1"
    );
    for of in ["n", "g"] {
        for cover in ["node.set-clip", "node.set-mask"] {
            let method = if cover == "node.set-mask" { "0" } else { "" };
            let cover = format!("{cover} {of} 1 m {method}");
            let (pixels, _) = scripted(&[&grouped, &cover]);
            assert!(pixels.iter().all(|&pixel| pixel == 0), "{cover}");
            let copy = format!("node.detach g\nc = node.duplicate {of}\nnode.add r c");
            let (pixels, _) = scripted(&[&grouped, &cover, &copy]);
            assert!(pixels.iter().all(|&pixel| pixel == 0), "a copy of {cover}");
            let path = "rect m 0 0 99 99 0\nfill m 0xFF";
            let (pixels, _) = scripted(&[&grouped, &cover, path]);
            assert!(pixels == scripted(&[square]).0, "{cover}");
        }
    }
}
