//! What a script fills of an animation, and the moments it finds by their names.

use std::rc::Rc;

use super::draw_tests::{scripted, SIDE};
use crate::assets::Assets;
use crate::scene::Scene;
use crate::{ColorSpace, Player};

/// The kinds of slots, by their numbers in the contract.
const COLOR: u32 = 0;
const TEXT: u32 = 1;
const IMAGE: u32 = 2;
const NUMBER: u32 = 3;
const POINT: u32 = 4;

/// What there is to fill in `open`, as it is there and as the test fills it. They are in the
/// order of their ids, which is that of their numbers.
const SLOTS: [(&str, u32, &str, &str); 5] = [
    ("color", COLOR, "[1,0,0]", "[0.2,0.4,0.8]"),
    ("image", IMAGE, "red.png", "squares"),
    ("place", POINT, "[30,70]", "[60,75]"),
    ("text", TEXT, "One", "é \\\" 2"),
    ("turn", NUMBER, "0", "30"),
];
/// And the calls that do.
const FILLS: [&str; 5] = [
    "slots.set-color t 0 0x3366CC00",
    "x = slots.set-image t 1 'squares'",
    "slots.set-point t 2 60 75",
    "slots.set-text t 3 'é~\"~2'",
    "slots.set-number t 4 30",
];

const OPEN: &str = r#"{"v":"5.7.0","fr":10,"ip":2,"op":12,"w":100,"h":100,
"markers":[{"cm":"walk","tm":4,"dr":3},{"cm":"moment","tm":5,"dr":0},{"cm":"late","tm":9,"dr":50},
    {"cm":"early","tm":0,"dr":3},{"cm":"walk","tm":8,"dr":1},{"tm":1}],
"fonts":{"list":[{"fFamily":"Public","fName":"Public","fStyle":"Regular"}]},
"assets":[{"id":"i","w":32,"h":16,"u":"","p":"<image>","e":0,"sid":"image"}],
"layers":[
{"ty":5,"ind":1,"ip":2,"op":12,"st":0,"ks":{"o":{"k":100},"r":{"k":0},"p":{"k":[5,30]},"a":{"k":[0,0]},"s":{"k":[100,100]}},
    "t":{"a":[],"d":{"sid":"text","k":[{"s":{"f":"Public","fc":[0,0,1],"s":24,"t":"<text>","j":0},"t":0}]},"m":{"a":{"k":[0,0]}},"p":{}}},
{"ty":2,"ind":2,"refId":"i","ip":2,"op":12,"st":0,"ks":{"o":{"k":100},"r":{"k":0},"p":{"k":[60,40]},"a":{"k":[0,0]},"s":{"k":[100,100]}}},
{"ty":4,"ind":3,"ip":2,"op":12,"st":0,"ks":{"o":{"a":1,"k":[{"t":2,"s":[100],"i":{"x":1,"y":1},"o":{"x":0,"y":0}},{"t":12,"s":[50]}]},
    "r":{"sid":"turn","k":<turn>},"p":{"sid":"place","k":<place>},"a":{"k":[0,0]},"s":{"k":[100,100]}},
    "shapes":[{"ty":"gr","it":[{"ty":"rc","p":{"k":[0,0]},"s":{"k":[20,30]},"r":{"k":0}},
    {"ty":"fl","c":{"sid":"color","k":<color>},"o":{"k":100}},
    {"ty":"tr","p":{"k":[0,0]},"a":{"k":[0,0]},"s":{"k":[100,100]},"r":{"k":0},"o":{"k":100}}]}]}
]}"#;

/// `open`, and the same as if its designer had it as the test fills it: `filled:color`, say, or
/// `filled:all`.
pub(super) fn asset(name: &str) -> Option<Vec<u8>> {
    let filled = match name.split_once(':') {
        Some(("filled", slot)) => slot,
        None if name == "open" => "",
        None if name == "every" => return Some(every().into_bytes()),
        None if name == "computed" => {
            let json = String::from_utf8(asset("open")?).unwrap();
            let by = r#""sid":"text","x":"var $bm_rt = 'Computed';","#;
            return Some(json.replace(r#""sid":"text","#, by).into_bytes());
        }
        None if name == "often" => return Some(often().into_bytes()),
        _ => return None,
    };
    let mut json = OPEN.to_owned();
    for (id, _, designed, set) in SLOTS {
        let is_filled = filled == id || filled == "all";
        json = json.replace(&format!("<{id}>"), if is_filled { set } else { designed });
    }

    Some(json.into_bytes())
}

const START: &str = "r = root\n t = node.new 4\n node.add r t\n animation.load t 'open' 512";

fn shows(name: &str, frame: &str) -> Vec<u32> {
    let calls = START.replace("open", name);
    scripted(&[&format!("{calls}\n animation.set-frame t {frame}")]).0
}

/// A slot that is filled draws what the animation would, had the designer made it so.
#[test]
fn a_slot_is_as_if_it_was_designed_so() {
    let find = SLOTS
        .iter()
        .map(|(id, kind, ..)| format!("slots.find t '{id}' 0x{kind} 512"));
    let find: Vec<_> = find.collect();
    let start = format!("{START}\n {}", find.join("\n"));
    let designed = shows("open", "3");
    for ((id, ..), fill) in SLOTS.iter().zip(FILLS) {
        let expected = shows(&format!("filled:{id}"), "3");
        assert!(expected != designed, "{id} is not to be seen");
        // At once, later on, and once more after another frame was shown.
        let frame = "animation.set-frame t 3";
        for frames in [
            vec![format!("{start}\n {fill}\n {frame}")],
            vec![start.clone(), format!("{frame}\n {fill}")],
            vec![format!("{start}\n {frame}"), fill.to_owned()],
            vec![format!("{start}\n {fill}"), frame.to_owned()],
        ] {
            let frames: Vec<_> = frames.iter().map(String::as_str).collect();
            let (pixels, is_drawn) = scripted(&frames);
            assert!(is_drawn && pixels == expected, "{id}: {frames:?}");
        }
        // The same again is nothing new.
        let (pixels, is_drawn) = scripted(&[&format!("{start}\n {frame}\n {fill}"), fill]);
        assert!(!is_drawn && pixels == expected, "{id}");
        // And as it was, whatever the others are.
        let nth = SLOTS.iter().position(|(slot, ..)| slot == id).unwrap();
        let reset = format!("slots.reset t 0x{nth}");
        let (pixels, is_drawn) = scripted(&[&format!("{start}\n {frame}\n {fill}"), &reset]);
        assert!(is_drawn && pixels == designed, "{id}");
        let (_, is_drawn) = scripted(&[&format!("{start}\n {frame}"), &reset]);
        assert!(!is_drawn, "{id}");
    }

    let all = FILLS.join("\n");
    let expected = shows("filled:all", "3");
    let (pixels, _) = scripted(&[&start, &all, "animation.set-frame t 3"]);
    assert!(pixels == expected);
    // One of them reset leaves the others.
    let but_one = scripted(&[&start, &all, "slots.reset t 0x0\n animation.set-frame t 3"]).0;
    assert!(but_one != expected && but_one != designed);
    let (pixels, _) = scripted(&[
        &start,
        &all,
        "slots.reset t 0x0",
        FILLS[0],
        "animation.set-frame t 3",
    ]);
    assert!(pixels == expected);
}

/// Also of a text that works out by itself what it says.
#[test]
fn a_text_says_what_the_script_has_it_say() {
    let find = "slots.find t 'text' 0x1 512";
    let filled = |name: &str| {
        let start = START.replace("open", name);
        let frame = format!("{start}\n {find}\n {}\n animation.set-frame t 3", FILLS[3]);
        scripted(&[&frame]).0
    };
    let expected = shows("filled:text", "3");
    assert!(filled("open") == expected);
    assert!(shows("computed", "3") != shows("open", "3"));
    assert!(filled("computed") == expected);
}

/// Of one node only, but for its copies.
#[test]
fn each_node_has_its_own_slots() {
    let all = FILLS.join("\n");
    let designed = shows("open", "3");
    let filled = shows("filled:all", "3");
    let at_3 = "animation.set-frame t 3";
    let is_drawn_as = |frames: &[&str], expected: &[u32], what: &str| {
        assert!(scripted(frames).0 == expected, "{what}");
    };

    let other = "o = node.new 4\n animation.load o 'open' 512\n node.add r o\n node.detach t\n
        animation.set-frame o 3";
    is_drawn_as(&[START, &all, other], &designed, "another node");
    let copy = "o = node.duplicate t\n node.add r o\n node.detach t\n animation.set-frame o 3";
    is_drawn_as(&[START, &all, copy], &filled, "a copy");
    is_drawn_as(
        &[&format!("{START}\n {all}\n {copy}")],
        &filled,
        "a copy, at once",
    );
    let but_one = scripted(&[START, &all, "slots.reset t 0x0\n animation.set-frame t 3"]).0;
    let apart = format!("{copy}\n slots.reset o 0x0");
    is_drawn_as(&[START, &all, &apart], &but_one, "a copy, on its own");
    let apart = format!("o = node.duplicate t\n slots.reset o 0x0\n {at_3}");
    is_drawn_as(&[START, &all, &apart], &filled, "the first of the two");

    let again = format!("animation.load t 'open' 512\n {at_3}");
    is_drawn_as(&[START, &all, &again], &designed, "loaded again");
    let failed = format!("animation.load t 'none' 512\n {at_3}");
    is_drawn_as(&[START, &all, &failed], &filled, "nothing loaded");
    // It is told once it is seen.
    let hidden = format!("node.set-visible t 0x0\n {all}\n {at_3}");
    is_drawn_as(
        &[START, &hidden, "node.set-visible t 0x1"],
        &filled,
        "seen again",
    );
    let (_, is_drawn) = scripted(&[START, "node.set-visible t 0x0", &all]);
    assert!(!is_drawn);
}

fn assets() -> Assets {
    Assets {
        user: Some(Rc::new(super::kind_tests::asset)),
        ..Assets::default()
    }
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
    player
}

fn shown(scene: &mut Scene, name: &str) -> u32 {
    let id = scene.reserve().unwrap();
    scene.create_animation(id).unwrap();
    scene.add(1, id).unwrap();
    scene.load_animation(id, name.as_bytes()).unwrap().unwrap();
    id
}

#[test]
fn only_a_slot_of_that_kind_is_found() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let id = shown(&mut scene, "open");
    let mut found = Vec::new();
    for (slot, is, ..) in SLOTS {
        for kind in 0..6 {
            let one = scene.find_slot(id, slot.as_bytes(), kind).unwrap();
            assert_eq!(one.is_some(), kind == is, "{slot} {kind}");
            found.extend(one);
        }
    }
    assert_eq!(found, [0, 1, 2, 3, 4]);
    for no in ["", "colors", "colo", "\u{1}"] {
        assert_eq!(scene.find_slot(id, no.as_bytes(), COLOR), Ok(None), "{no}");
    }
    assert_eq!(scene.find_slot(id, b"\xFF", COLOR), Ok(None));

    // The same for each node that shows it, and not for others.
    let next = shown(&mut scene, "open");
    assert_eq!(scene.find_slot(next, b"turn", NUMBER), Ok(Some(4)));
    let other = shown(&mut scene, "filled:all");
    let turn = scene.find_slot(other, b"turn", NUMBER).unwrap().unwrap();
    assert_ne!(turn, 4);
    scene.set_slot_number(next, 4, 1.0).unwrap();
    for (node, slot) in [(other, 4), (id, turn), (id, 5), (id, u32::MAX)] {
        assert!(scene.set_slot_number(node, slot, 1.0).is_err(), "{slot}");
        assert!(scene.reset_slot(node, slot).is_err(), "{slot}");
    }
    // Nor for another kind, for nothing shown, or for what is no animation.
    assert!(scene.set_slot_number(id, 0, 1.0).is_err());
    assert!(scene.set_slot_color(id, 1, 1).is_err());
    assert!(scene.set_slot_text(id, 4, b"").is_err());
    assert!(scene.set_slot_point(id, 4, [0.0; 2]).is_err());
    for name in [&b"squares"[..], b"none"] {
        assert!(scene.set_slot_image(id, 4, name).is_err());
    }
    let empty = scene.reserve().unwrap();
    scene.create_animation(empty).unwrap();
    assert_eq!(scene.find_slot(empty, b"turn", NUMBER), Ok(None));
    assert_eq!(scene.marker(empty, b"walk"), Ok(None));
    assert!(scene.set_slot_number(empty, 4, 1.0).is_err());
    assert!(scene.find_slot(1, b"turn", NUMBER).is_err());
}

#[test]
fn what_a_slot_cannot_be_is_refused() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let id = shown(&mut scene, "open");
    for number in [f32::NAN, f32::INFINITY, 1e30] {
        assert!(scene.set_slot_number(id, 4, number).is_err());
        assert!(scene.set_slot_point(id, 2, [0.0, number]).is_err());
    }
    assert!(scene.set_slot_text(id, 3, b"\xFF").is_err());
    assert!(scene.set_slot_text(id, 3, &[b'a'; (1 << 16) + 1]).is_err());
    scene.set_slot_text(id, 3, &[b'a'; 1 << 16]).unwrap();
    // A zero is nothing to see, and what follows it is there.
    scene.set_slot_text(id, 3, b"a\0b\"\\\n\x01").unwrap();
    // There are no such images, and the slot stays as it was.
    for name in ["none", "broken", "words", "", "\u{1}squares"] {
        assert_eq!(
            scene.set_slot_image(id, 1, name.as_bytes()),
            Ok(false),
            "{name}"
        );
    }
    assert_eq!(scene.set_slot_image(id, 1, b"squares"), Ok(true));
    scene.go_on(0.0);
    scene.flush().unwrap();
}

/// What it is told is where it asked for it.
#[test]
fn a_script_fills_what_it_found() {
    let text = r#"(module
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/animation@0.1.0" "load" (func $load (param i32 i32 i32 i32)))
        (import "dotlottie:script/animation@0.1.0" "set-frame" (func $show (param i32 f32)))
        (import "dotlottie:script/animation@0.1.0" "marker" (func $marker (param i32 i32 i32 i32)))
        (import "dotlottie:script/slots@0.1.0" "find" (func $find (param i32 i32 i32 i32 i32)))
        (import "dotlottie:script/slots@0.1.0" "set-number" (func $fill (param i32 i32 f32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "openlatewalkturnnone")
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (local $n i32)
            (memory.fill (i32.const 512) (i32.const 0xFF) (i32.const 64))
            (local.set $n (call $new (i32.const 4)))
            (call $add (i32.const 1) (local.get $n))
            (call $load (local.get $n) (i32.const 0) (i32.const 4) (i32.const 640))
            (call $marker (local.get $n) (i32.const 16) (i32.const 4) (i32.const 512))
            (if (i32.load8_u (i32.const 512)) (then unreachable))
            (call $find (local.get $n) (i32.const 16) (i32.const 4) (i32.const 3) (i32.const 512))
            (if (i32.load8_u (i32.const 512)) (then unreachable))
            (call $marker (local.get $n) (i32.const 4) (i32.const 4) (i32.const 512))
            (call $find (local.get $n) (i32.const 12) (i32.const 4) (i32.const 3) (i32.const 528))
            (if (i32.ne (i32.load8_u (i32.const 512)) (i32.const 1)) (then unreachable))
            (if (i32.ne (i32.load8_u (i32.const 528)) (i32.const 1)) (then unreachable))
            ;; Of ten frames, those from the seventh on.
            (if (f32.ne (f32.load (i32.const 520)) (f32.const 10)) (then unreachable))
            (call $show (local.get $n) (f32.load (i32.const 516)))
            (call $fill (local.get $n) (i32.load (i32.const 532)) (f32.const 30)))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#;
    let mut player = Player::new();
    player
        .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
        .unwrap();
    player.set_asset_resolver(super::kind_tests::asset);
    let wasm = wat::parse_str(text).unwrap();
    let side = SIDE as f32;
    player.load_script_data(&wasm, side, side).unwrap();
    player.tick(10.0).unwrap();
    assert_eq!(player.script_error(), None);
    assert!(player.pixels() == shows("filled:turn", "7"));
}

/// `open` with a text that is another in each of 100 frames.
fn often() -> String {
    let json = String::from_utf8(asset("open").unwrap()).unwrap();
    let from = json.find(r#"{"s":{"f":"Public""#).unwrap();
    let to = from + json[from..].find("}]").unwrap() + 1;
    let frames: Vec<_> = (0..100)
        .map(|nth| json[from..to].replace(r#""t":0}"#, &format!(r#""t":{nth}}}"#)))
        .collect();

    format!("{}{}{}", &json[..from], frames.join(","), &json[to..])
}

/// What ThorVG has to read is counted, however little a script says to have it do that.
#[test]
fn what_it_takes_to_fill_slots_is_counted() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let once = shown(&mut scene, "open");
    let often = shown(&mut scene, "often");
    let [text, texts] =
        [once, often].map(|id| scene.find_slot(id, b"text", TEXT).unwrap().unwrap());
    scene.flush().unwrap();
    let long = [b'a'; 1 << 16];
    scene.set_slot_text(once, text, &long).unwrap();
    scene.set_slot_text(often, texts, b"short").unwrap();
    assert!(scene.set_slot_text(often, texts, &long).is_err());
    // What it says already it need not read again, and only the text itself is counted.
    for _ in 0..100 {
        scene.set_slot_text(once, text, &long).unwrap();
        scene.set_slot_text(often, texts, b"short").unwrap();
    }
    let others = |nth: &u8| scene.set_slot_text(once, text, &[*nth; 1 << 16]).is_ok();
    assert!((b'A'..b'z').take_while(others).count() < 40);

    // As often as it is copied, which needs no other call.
    let copies = |scene: &mut Scene, id| {
        scene.flush().unwrap();
        let copy = |_: &u32| {
            let to = scene.reserve().unwrap();
            scene.duplicate(id, to).is_ok()
        };
        (0..200).take_while(copy).count()
    };
    let plain = shown(&mut scene, "open");
    assert_eq!(copies(&mut scene, plain), 200);
    let filled = copies(&mut scene, once);
    assert!((1..60).contains(&filled), "{filled}");
}

/// They are counted from the first frame that is shown, which is not the first of the time that
/// the designer had.
#[test]
fn a_marker_is_where_its_frames_are() {
    let _player = player();
    let mut scene = Scene::new(assets()).unwrap();
    let id = shown(&mut scene, "open");
    for (name, expected) in [
        ("walk", Some([2.0, 5.0])),
        ("moment", Some([3.0, 3.0])),
        // What there is of it.
        ("late", Some([7.0, 10.0])),
        ("early", Some([0.0, 1.0])),
        ("none", None),
        ("", None),
    ] {
        assert_eq!(scene.marker(id, name.as_bytes()), Ok(expected), "{name}");
    }
    let plain = shown(&mut scene, "walk");
    assert_eq!(scene.marker(plain, b"walk"), Ok(None));
    assert_eq!(scene.find_slot(plain, b"color", COLOR), Ok(None));
}

/// Slots in every place that a Lottie has a property in. Those that are found start with `+`.
fn every() -> String {
    let still =
        r#""ks":{"o":{"k":100},"r":{"k":0},"p":{"k":[50,50]},"a":{"k":[0,0]},"s":{"k":[100,100]}}"#;
    let number = |id: &str| format!(r#"{{"sid":"{id}","k":7}}"#);
    let point = |id: &str| format!(r#"{{"sid":"{id}","k":[7,9]}}"#);
    let color = |id: &str| format!(r#"{{"sid":"{id}","k":[1,0,0,1]}}"#);
    let path = r#"{"k":{"i":[[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0]],"v":[[0,0],[30,0],[30,30]],"c":true}}"#;
    let open_path = path.replace("{\"k\":{\"i\"", "{\"sid\":\"path\",\"k\":{\"i\"");
    let transform = format!(
        r#""o":{},"r":{},"p":{},"a":{},"s":{},"sk":{},"sa":{}"#,
        number("+o"),
        number("+r"),
        point("+p"),
        point("+a"),
        point("+s"),
        number("+sk"),
        number("+sa")
    );
    let fill = format!(
        r#"{{"ty":"fl","c":{},"o":{}}}"#,
        color("+fill"),
        number("+fill-o")
    );
    let shapes = [
        format!(r#"{{"ty":"sh","ks":{open_path}}}"#),
        format!(r#"{{"ty":"rc","p":{},"s":{},"r":{}}}"#, point("+rect-p"), point("+rect-s"), number("+rect-r")),
        format!(r#"{{"ty":"el","p":{},"s":{}}}"#, point("+ellipse-p"), point("+ellipse-s")),
        format!(
            r#"{{"ty":"sr","sy":1,"p":{},"pt":{},"r":{},"or":{},"os":{},"ir":{},"is":{}}}"#,
            point("+star-p"), number("+star-pt"), number("+star-r"), number("+star-or"),
            number("+star-os"), number("+star-ir"), number("+star-is")
        ),
        fill.clone(),
        format!(
            r#"{{"ty":"st","c":{},"o":{},"w":{},"lc":1,"lj":1,"ml":4,"d":[{{"n":"d","v":{}}},{{"n":"g","v":{{"k":3}}}}]}}"#,
            color("+stroke"), number("+stroke-o"), number("+stroke-w"), number("dash")
        ),
        format!(
            r#"{{"ty":"gf","t":2,"o":{},"s":{},"e":{},"h":{},"a":{},"g":{{"p":2,"k":{{"sid":"stops","k":[0,1,0,0,1,0,0,1]}}}}}}"#,
            number("+gradient-o"), point("+gradient-s"), point("+gradient-e"), number("+gradient-h"), number("+gradient-a")
        ),
        format!(r#"{{"ty":"tm","m":1,"s":{},"e":{},"o":{}}}"#, number("+trim-s"), number("+trim-e"), number("+trim-o")),
        format!(r#"{{"ty":"rd","r":{}}}"#, number("+round")),
        format!(r#"{{"ty":"op","lj":1,"a":{},"ml":{}}}"#, number("+offset"), number("+offset-ml")),
        format!(r#"{{"ty":"pb","a":{}}}"#, number("+pucker")),
        format!(r#"{{"ty":"zz","r":{},"s":{},"pt":{}}}"#, number("zz-r"), number("+zz-s"), number("zz-pt")),
        format!(
            r#"{{"ty":"rp","c":{},"o":{},"m":1,"tr":{{"ty":"tr","p":{},"a":{},"s":{},"r":{},"so":{},"eo":{}}}}}"#,
            number("+repeat"), number("+repeat-o"), point("+repeat-p"), point("+repeat-a"),
            point("+repeat-s"), number("+repeat-r"), number("+repeat-so"), number("+repeat-eo")
        ),
        r#"{"ty":"tr","p":{"k":[0,0]},"a":{"k":[0,0]},"s":{"k":[100,100]},"r":{"k":0},"o":{"k":100}}"#.to_owned(),
    ];
    let document = |id: &str, font: &str| {
        format!(
            r#"{{"sid":"{id}","k":[{{"t":0,"s":{{{font}"fc":[0,0,1],"s":20,"t":"abc","j":0}}}}]}}"#
        )
    };
    let public = r#""f":"Public","#;
    let range = format!(
        r#"{{"nm":"r","s":{{"t":0,"b":1,"rn":0,"sh":1,"a":{},"s":{},"e":{},"o":{},"xe":{},"ne":{},"sm":{}}},"a":{{"o":{},"r":{},"p":{},"s":{},"a":{},"fc":{},"fo":{},"sc":{},"so":{},"sw":{},"t":{},"ls":{}}}}}"#,
        number("+range-a"),
        number("+range-s"),
        number("+range-e"),
        number("+range-o"),
        number("+range-xe"),
        number("+range-ne"),
        number("+range-sm"),
        number("+style-o"),
        number("+style-r"),
        point("+style-p"),
        point("+style-s"),
        point("style-a"),
        color("+style-fc"),
        number("+style-fo"),
        color("+style-sc"),
        number("+style-so"),
        number("+style-sw"),
        number("+style-t"),
        number("+style-ls")
    );
    let layers = [
        format!(
            r#""ty":4,"ks":{{{transform}}},"shapes":[{{"ty":"gr","it":[{}]}}]"#,
            shapes.join(",")
        ),
        // Each value on its own.
        format!(
            r#""ty":4,"ks":{{"o":{{"k":100}},"r":{{"k":0}},"p":{{"s":true,"x":{},"y":{}}},"a":{{"k":[0,0]}},"s":{{"k":[100,100]}}}},"shapes":[]"#,
            number("split-x"),
            number("split-y")
        ),
        format!(
            r#""ty":4,"ddd":1,"ks":{{"o":{{"k":100}},"rx":{},"ry":{},"rz":{},"or":{},"p":{{"k":[0,0]}},"a":{{"k":[0,0]}},"s":{{"k":[100,100]}}}},"shapes":[]"#,
            number("turn-x"),
            number("turn-y"),
            number("turn-z"),
            point("orient")
        ),
        format!(
            r#""ty":4,{still},"hasMask":true,"masksProperties":[{{"inv":false,"mode":"a","pt":{},"o":{},"x":{}}}],"shapes":[{}]"#,
            path.replace("{\"k\"", "{\"sid\":\"mask-pt\",\"k\""),
            number("mask-o"),
            number("mask-x"),
            fill
        ),
        format!(
            r#""ty":4,{still},"ef":[{{"ty":21,"nm":"fill","ef":[{{"ty":2,"v":{}}},{{"ty":0,"v":{}}}]}}],"shapes":[]"#,
            color("effect"),
            number("effect-o")
        ),
        format!(
            r#""ty":5,{still},"t":{{"a":[{range}],"d":{},"m":{{"a":{}}},"p":{{}}}}"#,
            document("+text", public),
            point("+align")
        ),
        // ThorVG ends the process for one that is drawn.
        format!(
            r#""ty":5,"hd":true,{still},"t":{{"a":[],"d":{},"m":{{"a":{{"k":[0,0]}}}},"p":{{}}}}"#,
            document("no-font", "")
        ),
        format!(
            r#""ty":5,{still},"masksProperties":[{{"mode":"n","pt":{path},"o":{{"k":100}},"x":{{"k":0}}}}],"t":{{"a":[],"d":{},"m":{{"a":{{"k":[0,0]}}}},"p":{{"m":0,"f":{},"l":{},"a":{{"k":0}},"p":{},"r":{{"k":0}}}}}}"#,
            document("+path-text", public),
            number("path-f"),
            number("path-l"),
            number("path-p")
        ),
        // Of two kinds, and of a kind in one place that is refused.
        format!(
            r#""ty":4,"ks":{{"o":{},"r":{},"p":{},"a":{{"k":[0,0]}},"s":{{"k":[100,100]}}}},"masksProperties":[{{"mode":"a","pt":{path},"o":{},"x":{{"k":0}}}}],"shapes":[]"#,
            number("two-kinds"),
            number("two-places"),
            point("two-kinds"),
            number("two-places")
        ),
        // To ThorVG those are not one type, though both are numbers.
        format!(
            r#""ty":4,"ks":{{"o":{},"r":{},"p":{{"k":[0,0]}},"a":{{"k":[0,0]}},"s":{{"k":[100,100]}}}},"shapes":[{{"ty":"gr","hd":true,"it":[{{"ty":"fl","c":{},"o":{{"k":100}}}}]}},{{"nm":"a","c":{},"o":{{"k":100}},"ty":"fl"}},{{"ty":"tm","m":1,"s":{},"e":{},"o":{{"k":0}}}}]"#,
            number("two-types"),
            number("two-types"),
            color("hidden"),
            color("+type-last"),
            number("twice"),
            number("twice")
        ),
        format!(
            r#""ty":4,"hd":true,"ks":{{"o":{{"k":100}},"r":{},"p":{{"k":[0,0]}},"a":{{"k":[0,0]}},"s":{{"k":[100,100]}}}},"shapes":[{{"ty":"fl","c":{},"o":{{"k":100}}}}]"#,
            number("+hidden-r"),
            color("in-hidden")
        ),
        format!(
            r#""ty":4,{still},"shapes":[{{"ty":"fl","fillEnabled":false,"c":{},"o":{{"k":100}}}}]"#,
            color("not-enabled")
        ),
        format!(
            r#""ty":4,{still},"shapes":[{{"nm":"ty","ty":"fl","c":{},"o":{{"k":100}}}}]"#,
            color("named-ty")
        ),
        format!(r#""ty":2,"refId":"i",{still}"#),
        format!(
            r#""ty":0,"refId":"c","w":100,"h":100,{still},"tm":{}"#,
            number("+remap")
        ),
    ];
    let layers: Vec<_> = layers
        .iter()
        .enumerate()
        .map(|(nth, layer)| format!(r#"{{"ind":{},"ip":0,"op":10,"st":0,{layer}}}"#, nth + 1))
        .collect();
    let nested = format!(
        r#"{{"ind":1,"ip":0,"op":10,"st":0,"ty":4,{still},"shapes":[{{"ty":"rc","p":{{"k":[0,0]}},"s":{{"k":[20,20]}},"r":{{"k":0}}}},{{"ty":"fl","c":{{"sid":"+shared"}},"o":{}}}]}}"#,
        number("+nested-o")
    );

    format!(
        r#"{{"v":"5.7.0","fr":10,"ip":0,"op":10,"w":100,"h":100,"slots":{{"+shared":{{"p":{{"a":0,"k":[0,1,0,1]}}}}}},
        "fonts":{{"list":[{{"fFamily":"Public","fName":"Public","fStyle":"Regular"}}]}},
        "assets":[{{"id":"i","w":20,"h":10,"u":"","p":"red.png","e":0,"sid":"+image"}},{{"id":"c","layers":[{nested}]}}],
        "layers":[{}]}}"#,
        layers.join(",")
    )
}

/// ThorVG ends the process for a slot of which it does not know what it is, or whose. So those
/// that are found are all filled, and none that it is known for is.
#[test]
fn every_slot_that_is_found_can_be_filled() {
    let json = every();
    crate::json::Value::parse(&json).unwrap();
    let mut ids: Vec<&str> = json
        .split(r#""sid":""#)
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert!(ids.len() > 70);

    let mut player = player();
    player.set_asset_resolver(super::kind_tests::asset);
    let start = START.replace("open", "every");
    let mut scene = Scene::new(assets()).unwrap();
    let id = shown(&mut scene, "every");
    let mut fills = Vec::new();
    for slot in ids {
        let found: Vec<_> = (0..5)
            .filter_map(|kind| Some((kind, scene.find_slot(id, slot.as_bytes(), kind).unwrap()?)))
            .collect();
        assert_eq!(
            found.len(),
            usize::from(slot.starts_with('+')),
            "{slot}: {found:?}"
        );
        fills.extend(found.iter().map(|(kind, nth)| match *kind {
            COLOR => format!("slots.set-color t 0x{nth:x} 0x00FF00FF"),
            TEXT => format!("slots.set-text t 0x{nth:x} 'xyz'"),
            IMAGE => format!("x = slots.set-image t 0x{nth:x} 'squares'"),
            NUMBER => format!("slots.set-number t 0x{nth:x} 11"),
            _ => format!("slots.set-point t 0x{nth:x} 11 13"),
        }));
    }
    // It says nothing of one that it does not know, and leaves the animation as it is.
    for (name, _) in json
        .split(r#""sid":""#)
        .skip(1)
        .map(|rest| rest.split_once('"').unwrap())
    {
        for kind in 0..5 {
            let Some(slot) = scene.find_slot(id, name.as_bytes(), kind).unwrap() else {
                continue;
            };
            match kind {
                COLOR => scene.set_slot_color(id, slot, 0x00FF_00FF),
                TEXT => scene.set_slot_text(id, slot, b"xyz"),
                IMAGE => scene
                    .set_slot_image(id, slot, b"squares")
                    .map(|is_there| assert!(is_there)),
                NUMBER => scene.set_slot_number(id, slot, 11.0),
                _ => scene.set_slot_point(id, slot, [11.0, 13.0]),
            }
            .unwrap();
        }
    }
    scene.flush().unwrap();
    let filled = scene.filled_slots(id);
    assert_eq!(filled.len(), fills.len());
    for (slot, is_taken) in filled {
        assert!(is_taken, "{slot}: {}", fills[usize::from(slot)]);
    }

    let designed = scripted(&[&start]).0;
    assert_eq!(designed.len(), (SIDE * SIDE) as usize);
    // Each by itself, one after the other, and all at once.
    let resets = fills.iter().map(|fill| {
        let mut words = fill.split_whitespace().skip_while(|word| *word != "t");
        format!("slots.reset t {}", words.nth(1).unwrap())
    });
    let resets: Vec<_> = resets.collect();
    let mut frames = vec![start.clone()];
    for (fill, reset) in fills.iter().zip(&resets) {
        frames.extend([fill.clone(), format!("{reset}\n animation.set-frame t 1")]);
        frames.push("animation.set-frame t 0".to_owned());
    }
    let frames: Vec<_> = frames.iter().map(String::as_str).collect();
    assert!(scripted(&frames).0 == designed);
    let (pixels, is_drawn) = scripted(&[&start, &fills.join("\n")]);
    assert!(is_drawn && pixels != designed);
    let (pixels, _) = scripted(&[&start, &fills.join("\n"), &resets.join("\n")]);
    assert!(pixels == designed);
}
