//! Scripts of a .lottie: which starts with it, on what stage, and until when it runs.

use std::ffi::{CStr, CString};

use super::draw_tests::script;
use super::ScriptError;
use crate::dotlottie::build_zip;
use crate::player::Error;
use crate::{ColorSlot, ColorSpace, Fit, Layout, Player, PlayerEvent, Rgba};

const SIDE: u32 = 100;
const NONE: u32 = 0;
const RED: u32 = 0xFF00_00FF;
const GREEN: u32 = 0xFF00_FF00;
const BLUE: u32 = 0xFFFF_0000;
const WHITE: u32 = 0xFFFF_FFFF;

/// The canvas at 10, at 30 and at 80 of its 100 pixels, both across and down. A script
/// here draws a red square of 20: on a stage of 100 it is only at the first of them, and
/// on one of 50, which the canvas shows twice as large, at the first two.
type Seen = [u32; 3];
const NONE_AT_ALL: Seen = [NONE; 3];
const SMALL_SQUARE: Seen = [RED, NONE, NONE];
const LARGE_SQUARE: Seen = [RED, RED, NONE];

fn player() -> Player {
    let mut player = Player::new();
    player
        .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
        .unwrap();
    player
}

fn seen(player: &Player) -> Seen {
    [10, 30, 80].map(|at| player.pixels()[at * SIDE as usize + at])
}

fn next(player: &mut Player) -> Seen {
    player.tick(16.0).unwrap();
    seen(player)
}

/// One of a colour, everywhere.
fn animation(side: u32, colour: &str) -> String {
    format!(
        r##"{{"v":"5.7.0","fr":60,"ip":0,"op":60,"w":{side},"h":{side},"assets":[],"layers":[{{
            "ty":1,"ind":1,"ip":0,"op":60,"st":0,"sw":{side},"sh":{side},"sc":"{colour}",
            "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[0,0,0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}}}}]}}"##
    )
}

fn square() -> Vec<u8> {
    script(&["rect n 0 0 20 20 0
        fill n 0xFF0000FF"])
}

/// A .lottie with the rest of that manifest, the animations `green` of 100 and `blue` of
/// 50, and `square`, `turns`, a square that is blue from its second frame on, `broken`,
/// which is no script, and `fails`, which stops as it starts.
fn file(manifest: &str) -> Vec<u8> {
    let manifest = format!(r#"{{"version":"2",{manifest}}}"#);
    let [green, blue] = [(100, "#00ff00"), (50, "#0000ff")].map(|(side, of)| animation(side, of));
    let fails = wat::parse_str(
        r#"(module (memory (export "memory") 1)
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) unreachable)
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#,
    )
    .unwrap();
    let turns = script(&[
        "rect n 0 0 20 20 0
            fill n 0xFF0000FF",
        "fill n 0x0000FFFF",
    ]);
    build_zip(&[
        ("manifest.json", manifest.as_bytes(), true),
        ("a/green.json", green.as_bytes(), true),
        ("a/blue.json", blue.as_bytes(), false),
        ("a/none.json", b"no Lottie", false),
        ("w/square.wasm", &square(), true),
        ("w/stored.wasm", &square(), false),
        ("w/turns.wasm", &turns, true),
        ("w/broken.wasm", b"no script", true),
        ("w/fails.wasm", &fails, true),
        (
            "t/tint.json",
            br#"{"rules":[{"id":"tint","type":"Color","value":[1,0,0]}]}"#,
            false,
        ),
    ])
}

const BOTH: &str = r#""animations":[{"id":"green"},{"id":"blue"}]"#;
const LISTED: &str = r#""scripts":[{"id":"square","width":100,"height":100}]"#;

fn started(manifest: &str) -> Player {
    let mut player = player();
    player.load_dotlottie_data(&file(manifest)).unwrap();
    player
}

/// One whose script draws over the green animation.
fn over_green() -> Player {
    let mut player = started(&format!(
        r#"{BOTH},{LISTED},"initial":{{"animation":"green","script":"square"}}"#
    ));
    assert_eq!(next(&mut player), [RED, GREEN, GREEN]);
    player
}

#[test]
fn what_starts_is_what_the_manifest_says() {
    let cases: [(&str, &str, Seen, Option<&CStr>); 7] = [
        // Though there are animations, which are the script's.
        (BOTH, r#""script":"square""#, SMALL_SQUARE, None),
        (
            r#""animations":[]"#,
            r#""script":"square""#,
            SMALL_SQUARE,
            None,
        ),
        (
            BOTH,
            r#""animation":"green","script":"stored""#,
            [RED, GREEN, GREEN],
            Some(c"green"),
        ),
        (
            BOTH,
            r#""animation":"green","script":"square""#,
            [RED, GREEN, GREEN],
            Some(c"green"),
        ),
        (BOTH, r#""animation":"blue""#, [BLUE; 3], Some(c"blue")),
        (BOTH, "", [GREEN; 3], Some(c"green")),
        (r#""animations":[]"#, "", NONE_AT_ALL, None),
    ];
    for (animations, initial, expected, id) in cases {
        let what = format!(r#"{animations},{LISTED},"initial":{{{initial}}}"#);
        let mut player = started(&what);
        assert_eq!(next(&mut player), expected, "{what}");
        assert_eq!(player.animation_id(), id, "{what}");
        let events = std::iter::from_fn(|| player.poll_event());
        let loads: Vec<_> = events
            .filter(|event| matches!(event, PlayerEvent::Load | PlayerEvent::LoadError))
            .collect();
        assert_eq!(loads, [PlayerEvent::Load], "{what}");
    }

    for nothing in ["", r#","scripts":[]"#, r#","scripts":[{"id":7}]"#] {
        let nothing = file(&format!(r#""animations":[]{nothing}"#));
        let loaded = player().load_dotlottie_data(&nothing);
        assert_eq!(loaded, Err(Error::AnimationNotFound));
    }
}
#[test]
fn its_stage_is_of_the_manifest_or_as_large_as_the_animation() {
    let listed = |sides: &str| format!(r#"{BOTH},"scripts":[{{"id":"square"{sides}}}]"#);
    let of_50 = listed(r#","width":50,"height":50"#);

    let mut alone = started(&format!(r#"{of_50},"initial":{{"script":"square"}}"#));
    assert_eq!(next(&mut alone), LARGE_SQUARE);

    let over = |listed: &str, animation: &str| {
        started(&format!(
            r#"{listed},"initial":{{"animation":"{animation}","script":"square"}}"#
        ))
    };
    assert_eq!(next(&mut over(&of_50, "green")), [RED, RED, GREEN]);
    // Without a size, or with half of one.
    for sides in ["", r#","width":50"#] {
        let listed = listed(sides);
        assert_eq!(next(&mut over(&listed, "green")), [RED, GREEN, GREEN]);
        let mut player = over(&listed, "blue");
        assert_eq!(next(&mut player), [RED, RED, BLUE]);
        // It keeps the one it started with.
        player.load_animation(c"green").unwrap();
        assert_eq!(next(&mut player), [RED, RED, GREEN]);
    }
    // And one that the manifest does not list.
    let unlisted = r#""animations":[{"id":"blue"}]"#;
    assert_eq!(next(&mut over(unlisted, "blue")), [RED, RED, BLUE]);
}

#[test]
fn a_file_without_an_animation_leaves_nothing_of_the_one_before() {
    let of_no_size = r#""animations":[],"scripts":[{"id":"square"}],"initial":{"script":"square"}"#;
    for autoplay in [true, false] {
        let mut player = started(BOTH);
        assert_eq!(next(&mut player), [GREEN; 3]);
        player.set_autoplay(true);
        player.tick(100.0).unwrap();
        assert!(player.current_frame() > 0.0);

        player.set_autoplay_scripts(autoplay);
        player.load_dotlottie_data(&file(of_no_size)).unwrap();
        // Before there is another tick.
        assert_eq!(seen(&player), NONE_AT_ALL);
        assert_eq!(player.animation_size(), (0.0, 0.0));
        assert_eq!((player.current_frame(), player.total_frames()), (0.0, 0.0));
        assert_eq!(player.play(), Err(Error::AnimationNotLoaded));
        assert_eq!(next(&mut player), NONE_AT_ALL);
        // Not the size of the animation before it.
        let no_size = ScriptError::Unsupported("a stage of no size");
        assert_eq!(player.script_error(), autoplay.then_some(&no_size));

        assert_eq!(player.load_animation(c""), Err(Error::AnimationNotFound));
        player.load_animation(c"blue").unwrap();
        assert_eq!(next(&mut player), [BLUE; 3]);
    }
}

#[test]
fn what_is_wrong_with_a_script_does_not_stop_the_animation() {
    let not_found = |id: &str| Some(ScriptError::NotFound(id.to_owned()));
    let cases = [
        (r#""script":"none""#, not_found("none")),
        (r#""script":"../a/green""#, not_found("../a/green")),
        (r#""script":"""#, not_found("")),
        (r#""script":7"#, None),
        (r#""script":null"#, None),
    ];
    let play = |initial: &str, scripts: &str| {
        let mut player = player();
        player.set_autoplay(true);
        let manifest =
            format!(r#"{BOTH},"scripts":{scripts},"initial":{{"animation":"green",{initial}}}"#);
        player.load_dotlottie_data(&file(&manifest)).unwrap();
        assert_eq!(next(&mut player), [GREEN; 3], "{initial}");
        assert!(player.current_frame() > 0.0, "{initial}");
        player.script_error().cloned()
    };
    for scripts in ["7", "null", r#"[7,{"name":"no id"}]"#] {
        for (initial, error) in &cases {
            assert_eq!(&play(initial, scripts), error, "{initial}");
        }
    }
    let error = play(r#""script":"broken""#, "[]").unwrap();
    assert!(matches!(error, ScriptError::Malformed(_)), "{error}");
    let error = play(r#""script":"fails""#, "[]").unwrap();
    assert!(matches!(error, ScriptError::Trap(_)), "{error}");
}

#[test]
fn it_runs_until_other_content_is_loaded() {
    const GREEN_ONLY: &str = r#""animations":[{"id":"green"}]"#;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/animations/lottie/walk.json"
    );
    let path = CString::new(path).unwrap();
    type Load<'a> = &'a dyn Fn(&mut Player) -> Result<(), Error>;
    let loads: [(&str, Load); 3] = [
        ("a .lottie", &|player| {
            player.load_dotlottie_data(&file(GREEN_ONLY))
        }),
        ("a Lottie", &|player| {
            player.load_animation_data(&animation(100, "#00ff00"))
        }),
        ("a path", &|player| player.load_animation_path(&path)),
    ];
    for (what, load) in loads {
        // Of the file, also if it was the app that started it.
        for by_app in [false, true] {
            let mut player = over_green();
            if by_app {
                player.load_script(c"square").unwrap();
            }
            player.load_animation(c"blue").unwrap();
            assert_eq!(next(&mut player), [RED, BLUE, BLUE], "{what}");
            load(&mut player).unwrap();
            assert_ne!(next(&mut player)[0], RED, "{what}");
        }

        // Of the app.
        let mut player = over_green();
        player.load_script_data(&square(), 100.0, 100.0).unwrap();
        load(&mut player).unwrap();
        assert_eq!(next(&mut player)[0], RED, "{what}");

        // Why it failed goes with it.
        let failed = format!(r#"{BOTH},"initial":{{"script":"fails"}}"#);
        let mut player = started(&failed);
        assert!(player.script_error().is_some());
        load(&mut player).unwrap();
        assert_eq!(player.script_error(), None, "{what}");
    }

    // One of a file takes the place of the app's.
    let mut player = player();
    let wide = script(&["rect n 0 0 100 100 0
        fill n 0x0000FFFF"]);
    player.load_script_data(&wide, 100.0, 100.0).unwrap();
    assert_eq!(next(&mut player), [BLUE; 3]);
    let alone = format!(r#""animations":[],{LISTED},"initial":{{"script":"square"}}"#);
    player.load_dotlottie_data(&file(&alone)).unwrap();
    assert_eq!(next(&mut player), SMALL_SQUARE);
}

#[test]
fn it_runs_on_if_another_file_does_not_open() {
    let mut player = over_green();
    let without = file(r#""animations":[{"id":"missing"}]"#);
    let nothing = file(r#""animations":[]"#);
    for (what, broken) in [
        ("no zip", &b"no zip"[..]),
        ("empty", &nothing),
        ("lacks one", &without),
    ] {
        assert!(player.load_dotlottie_data(broken).is_err(), "{what}");
        assert_eq!(next(&mut player), [RED, GREEN, GREEN], "{what}");
    }

    // The animation before it is gone here, so the script of that file is too, and that
    // of this one does not start.
    let no_lottie =
        file(r#""animations":[{"id":"none"}],"initial":{"animation":"none","script":"square"}"#);
    let loaded = player.load_dotlottie_data(&no_lottie);
    assert_eq!(loaded, Err(Error::InvalidAnimation));
    assert_eq!(player.script_error(), None);
    player
        .load_animation_data(&animation(100, "#0000ff"))
        .unwrap();
    assert_eq!(next(&mut player), [BLUE; 3]);
}

#[test]
fn an_app_can_start_it_itself() {
    let mut player = player();
    let not_found = |id: &str| Err(ScriptError::NotFound(id.to_owned()));
    assert_eq!(player.load_script(c"square"), not_found("square"));
    assert!(!player.is_script_running());

    assert!(player.autoplay_scripts());
    player.set_autoplay_scripts(false);
    let alone = file(&format!(
        r#"{BOTH},{LISTED},"initial":{{"script":"square"}}"#
    ));
    player.load_dotlottie_data(&alone).unwrap();
    assert_eq!(next(&mut player), NONE_AT_ALL);
    assert_eq!(player.script_error(), None);
    assert!(!player.is_script_running());

    assert_eq!(player.load_script(c"none"), not_found("none"));
    assert_eq!(player.script_error(), not_found("none").as_ref().err());
    assert_eq!(player.load_script(c"\xFF"), not_found("\u{FFFD}"));
    player.load_script(c"square").unwrap();
    assert_eq!(player.script_error(), None);
    assert_eq!(next(&mut player), SMALL_SQUARE);
    assert!(player.is_script_running());

    // It is only for what is loaded later.
    player.set_autoplay_scripts(true);
    player.unload_script();
    assert!(!player.is_script_running());
    assert_eq!(next(&mut player), NONE_AT_ALL);
    player.load_dotlottie_data(&alone).unwrap();
    assert_eq!(next(&mut player), SMALL_SQUARE);
}

#[test]
fn it_needs_a_render_target() {
    for initial in [
        r#""script":"square""#,
        r#""animation":"green","script":"square""#,
    ] {
        let mut player = Player::new();
        let file = file(&format!(r#"{BOTH},{LISTED},"initial":{{{initial}}}"#));
        assert_eq!(player.load_dotlottie_data(&file), Ok(()));
        assert_eq!(player.script_error(), Some(&ScriptError::NoTarget));

        player
            .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
            .unwrap();
        player.load_script(c"square").unwrap();
        assert_eq!(next(&mut player), SMALL_SQUARE);
    }
}

#[test]
fn the_background_is_behind_it() {
    let white = Rgba::new(255, 255, 255, 255);
    let alone = format!(r#"{BOTH},{LISTED},"initial":{{"script":"square"}}"#);

    let mut player = player();
    player.set_background(white).unwrap();
    // First with nothing before it, then after an animation, then after itself.
    for before in [None, Some(BOTH), None] {
        if let Some(before) = before {
            player.load_dotlottie_data(&file(before)).unwrap();
            assert_eq!(next(&mut player), [GREEN; 3]);
        }
        player.load_dotlottie_data(&file(&alone)).unwrap();
        assert_eq!(next(&mut player), [RED, WHITE, WHITE]);
    }
    player.set_background(Rgba::TRANSPARENT).unwrap();
    assert_eq!(next(&mut player), SMALL_SQUARE);

    let mut player = started(&alone);
    assert_eq!(next(&mut player), SMALL_SQUARE);
    player.set_background(white).unwrap();
    assert_eq!(next(&mut player), [RED, WHITE, WHITE]);
    player.load_animation(c"green").unwrap();
    assert_eq!(next(&mut player), [RED, GREEN, GREEN]);
}

/// Those are for an animation, and there is none.
#[test]
fn a_slot_or_a_theme_does_not_keep_it_from_being_drawn() {
    let alone = r#""animations":[{"id":"green"}],"themes":[{"id":"tint"}],
        "scripts":[{"id":"turns","width":100,"height":100}],"initial":{"script":"turns"}"#;
    type Set<'a> = &'a dyn Fn(&mut Player) -> Result<(), Error>;
    let sets: [(&str, Set); 3] = [
        ("a slot", &|player| {
            player.set_color_slot("tint", ColorSlot::new([1.0, 0.0, 0.0]))
        }),
        ("a theme", &|player| player.set_theme(c"tint")),
        ("no slot", &|player| player.clear_slot("tint")),
    ];
    for (what, set) in sets {
        let mut player = started(alone);
        set(&mut player).unwrap();
        assert_eq!(next(&mut player), SMALL_SQUARE, "{what}");
        set(&mut player).unwrap();
        assert_eq!(next(&mut player), [BLUE, NONE, NONE], "{what}");

        player.load_animation(c"green").unwrap();
        assert_eq!(next(&mut player), [BLUE, GREEN, GREEN], "{what}");
    }
}

/// Also if it does not change, nor where it is on the canvas.
#[test]
fn it_is_drawn_anew_on_a_canvas_of_another_size() {
    let alone = format!(r#"{BOTH},{LISTED},"initial":{{"script":"square"}}"#);
    let mut player = player();
    player
        .set_layout(Layout::new(Fit::None, [0.0, 0.0]))
        .unwrap();
    player.load_dotlottie_data(&file(&alone)).unwrap();
    assert_eq!(next(&mut player), SMALL_SQUARE);
    for side in [SIDE + 50, SIDE] {
        player
            .set_sw_target(side, side, ColorSpace::ABGR8888)
            .unwrap();
        player.tick(16.0).unwrap();
        let at = |at: u32| player.pixels()[(at * side + at) as usize];
        assert_eq!([10, 30, 80].map(at), SMALL_SQUARE, "{side}");
    }
}
