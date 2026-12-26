//! What a script is told of the device, by one that reads it.

use super::{link, mailbox, Given, InputEvent, Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Fit, Layout, Player};

const IMPORTS: &str = r#"
    (import "dotlottie:script/device@0.1.0" "event-at" (func $event (param i32 i32)))
    (import "dotlottie:script/device@0.1.0" "viewport" (func $viewport (param i32)))
    (import "dotlottie:script/device@0.1.0" "canvas-size" (func $canvas (param i32)))"#;
const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// Where the script below has what it read: how many events, the viewport as `init` and
/// as `update` saw it, and the events, each as an `option`.
const COUNT: u32 = 1024;
const AT_INIT: u32 = 1040;
const VIEWPORT: u32 = 1056;
const EVENTS: u32 = 2048;
const OPTION: u32 = 4 + mailbox::EVENT_LEN;

fn script(imports: &str, more: &str, init: &str, update: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {imports} (memory (export "memory") 1 9) {more}
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) {init})
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) (local $n i32)
            {update}))"#
    ))
    .unwrap()
}

/// Reads all there is, and the one after.
fn reader() -> Vec<u8> {
    let update = format!(
        "(loop $next
            (call $event (local.get $n)
                (i32.add (i32.const {EVENTS}) (i32.mul (local.get $n) (i32.const {OPTION}))))
            (if (i32.load
                    (i32.add (i32.const {EVENTS}) (i32.mul (local.get $n) (i32.const {OPTION}))))
                (then (local.set $n (i32.add (local.get $n) (i32.const 1))) (br $next))))
         (i32.store (i32.const {COUNT}) (local.get $n))
         (call $viewport (i32.const {VIEWPORT}))"
    );
    let init = format!("(call $viewport (i32.const {AT_INIT}))");
    script(IMPORTS, "", &init, &update)
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
    player
}

fn floats<const N: usize>(script: &Script, at: u32) -> [f32; N] {
    std::array::from_fn(|nth| f32::from_bits(script.vm.read(at + 4 * nth as u32)))
}

const EVENT: InputEvent = InputEvent {
    kind: InputEvent::POINTER_DOWN,
    modifiers: 0b1_0101,
    pointer: 40_000,
    code: 2,
    x: 10.0,
    y: 20.0,
    dx: 3.0,
    dy: 4.0,
    pressure: 0.5,
    age: 0.25,
};

#[test]
fn a_script_reads_what_happened_since_the_last_update() {
    let _player = player();
    let mut script = Script::load(&reader(), [64.0, 32.0], Assets::default()).unwrap();
    assert_eq!(floats(&script, AT_INIT), [0.0, 0.0, 64.0, 32.0]);

    let mut update = |events: &[InputEvent]| {
        for event in events {
            script.push(event);
        }
        script.tell(&PLAIN, [64.0, 32.0]).unwrap();
        script.update(0.0).unwrap();
        let event = |nth: u32| {
            let at = EVENTS + nth * OPTION;
            std::array::from_fn::<_, 9, _>(|nth| script.vm.read(at + 4 * nth as u32))
        };
        (script.vm.read(COUNT), [event(0), event(1)])
    };

    assert_eq!(update(&[]).0, 0);
    let key = InputEvent {
        kind: InputEvent::KEY_DOWN,
        code: 79,
        ..EVENT
    };
    let (count, [first, second]) = update(&[EVENT, key]);
    assert_eq!(count, 2);
    let numbers = [10.0, 20.0, 3.0, 4.0, 0.5, 0.25].map(f32::to_bits);
    // Some, then the kind, the modifiers and the first finger, and the button.
    assert_eq!(first[..3], [1, 2 | 0b1_0101 << 8 | 1 << 16, 2]);
    assert_eq!(first[3..], numbers);
    // A key is nowhere.
    assert_eq!(second[..3], [1, 7 | 0b1_0101 << 8, 79]);
    assert_eq!(second[3..], [0, 0, 0, 0, 0, 0.25_f32.to_bits()]);

    assert_eq!(update(&[]).0, 0);
    let many = [key; mailbox::MAX_EVENTS as usize];
    assert_eq!(update(&many).0, mailbox::MAX_EVENTS);
}

/// It is that of the canvas and not of the stage, in `init` too, and the new one once the
/// canvas has another. A script that asks for nothing else is told it.
#[test]
fn a_script_reads_how_many_pixels_the_canvas_has() {
    const LAST: u32 = (1 << 16) - 8;

    let _player = player();
    let import = r#"(import "dotlottie:script/device@0.1.0" "canvas-size"
        (func $canvas (param i32)))"#;
    let update = format!(
        "(i32.store (i32.const {VIEWPORT}) (i32.const 7))
         (call $canvas (i32.const {})) (call $canvas (i32.const {LAST}))",
        VIEWPORT - 8
    );
    let init = format!("(call $canvas (i32.const {AT_INIT}))");
    let wasm = script(import, "", &init, &update);
    let twice = [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];
    let given = Given::new(Assets::default());
    let mut script = Script::load_on(&wasm, [64.0, 32.0], given, &twice, [128.0, 100.0]).unwrap();
    assert_eq!(floats(&script, AT_INIT), [128.0, 100.0]);

    for canvas in [[128.0, 100.0], [1920.0, 1080.0], [1.0, 1.0]] {
        script.tell(&twice, canvas).unwrap();
        script.update(0.0).unwrap();
        assert_eq!(floats(&script, VIEWPORT - 8), canvas);
        assert_eq!(floats(&script, LAST), canvas);
        // No more than two numbers.
        assert_eq!(script.vm.read(VIEWPORT), 7);
    }
}

/// Every job is told the same, on any thread.
#[test]
fn a_job_reads_how_many_pixels_the_canvas_has() {
    const JOBS: u32 = 64;

    let _player = player();
    let imports = format!(
        r#"{IMPORTS} (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))"#
    );
    let job = format!(
        r#"(func (export "dotlottie:script/work@0.1.0#job") (param $n i32)
            (call $canvas (i32.add (i32.const {EVENTS}) (i32.mul (local.get $n) (i32.const 8)))))"#
    );
    let run = format!("(call $run (i32.const {JOBS}))");
    let wasm = script(&imports, &job, "", &run);
    let mut script = Script::load(&wasm, [64.0, 32.0], Assets::default()).unwrap();
    script.tell(&PLAIN, [640.0, 320.0]).unwrap();
    script.update(0.0).unwrap();
    for nth in 0..JOBS {
        assert_eq!(floats(&script, EVENTS + 8 * nth), [640.0, 320.0], "{nth}");
    }
}

/// The record as the Component Model lays it out is what the mailbox has.
#[test]
fn an_event_is_laid_out_as_the_wit_has_it() {
    use std::mem::offset_of;
    use wit_parser::{Resolve, SizeAlign, Type, TypeDefKind};

    let mut resolve = Resolve::default();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/wit");
    let (package, _) = resolve.push_dir(path).unwrap();
    let world = resolve.select_world(&[package], Some("script")).unwrap();
    let mut sizes = SizeAlign::default();
    sizes.fill(&resolve, world).unwrap();
    let (id, event) = resolve
        .types
        .iter()
        .find(|(_, of)| of.name.as_deref() == Some("event"))
        .unwrap();
    let TypeDefKind::Record(record) = &event.kind else {
        panic!("an event is a record");
    };
    let found: Vec<_> = sizes
        .field_offsets(record.fields.iter().map(|field| &field.ty))
        .iter()
        .zip(&record.fields)
        .map(|((at, _), field)| (field.name.as_str(), at.size_wasm32()))
        .collect();
    assert_eq!(
        found,
        [
            ("kind", offset_of!(InputEvent, kind)),
            ("modifiers", offset_of!(InputEvent, modifiers)),
            ("pointer", offset_of!(InputEvent, pointer)),
            ("code", offset_of!(InputEvent, code)),
            ("position", offset_of!(InputEvent, x)),
            ("movement", offset_of!(InputEvent, dx)),
            ("pressure", offset_of!(InputEvent, pressure)),
            ("age", offset_of!(InputEvent, age)),
        ]
    );
    // Of two numbers next to each other, x and then y, as those are here.
    let ends = [offset_of!(InputEvent, y), offset_of!(InputEvent, dy)];
    assert_eq!(
        ends,
        [offset_of!(InputEvent, x), offset_of!(InputEvent, dx)].map(|x| x + 4)
    );
    let size = sizes.size(&Type::Id(id)).size_wasm32();
    assert_eq!(size, mailbox::EVENT_LEN as usize);
    assert_eq!(size, size_of::<InputEvent>());
}

/// No index reaches past the events, and no place to put one is out of the script's
/// memory or in the mailbox.
#[test]
fn a_script_reads_only_events_and_writes_only_its_memory() {
    let _player = player();
    let run = |body: &str| {
        let wasm = script(IMPORTS, "", "", body);
        let mut script = Script::load(&wasm, [64.0, 32.0], Assets::default())?;
        script.push(&EVENT);
        script.tell(&PLAIN, [64.0, 32.0])?;
        script.update(0.0)?;
        Ok::<_, ScriptError>(script.vm.read(COUNT))
    };

    // 134,217,728 times 32 is 0 in 32 bits.
    for index in ["1", "254", "-1", "134217728", "-2147483648"] {
        let body = format!(
            "(i32.store (i32.const {COUNT}) (i32.const 7))
             (call $event (i32.const {index}) (i32.const {COUNT}))"
        );
        assert_eq!(run(&body), Ok(0), "{index}");
    }
    let last = (1 << 16) - OPTION;
    assert_eq!(
        run(&format!("(call $event (i32.const 0) (i32.const {last}))")),
        Ok(0)
    );
    for (function, to) in [
        ("$event (i32.const 0)", (last + 4) as i32),
        ("$event (i32.const 9)", -4),
        ("$event (i32.const 0)", -4),
        ("$event (i32.const 0)", -(mailbox::SIZE as i32)),
        ("$viewport", (1 << 16) - 12),
        ("$viewport", -16),
        ("$viewport", i32::MIN),
        ("$canvas", (1 << 16) - 4),
        ("$canvas", -8),
        ("$canvas", i32::MIN),
    ] {
        let ran = run(&format!("(call {function} (i32.const {to}))"));
        assert!(
            matches!(ran, Err(ScriptError::Trap(_))),
            "{function} {to}: {ran:?}"
        );
    }
}

/// A script that has jobs has its memory from the player, and one that grows it has
/// another after.
#[test]
fn input_is_told_wherever_the_memory_is() {
    let _player = player();
    let jobs = format!(
        r#"{IMPORTS} (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
        (func (export "dotlottie:script/work@0.1.0#job") (param i32))"#
    );
    for (imports, first) in [
        (IMPORTS, "(drop (memory.grow (i32.const 2)))"),
        (
            jobs.as_str(),
            "(call $run (i32.const 40)) (drop (memory.grow (i32.const 2)))",
        ),
    ] {
        let body = format!("{first} (call $event (i32.const 0) (i32.const {EVENTS}))");
        let wasm = script(imports, "", "", &body);
        let mut script = Script::load(&wasm, [64.0, 32.0], Assets::default()).unwrap();
        for nth in 1..=3 {
            script.push(&InputEvent {
                kind: InputEvent::TEXT,
                code: nth,
                ..EVENT
            });
            script.tell(&PLAIN, [64.0, 32.0]).unwrap();
            script.update(0.0).unwrap();
            assert_eq!([0, 8].map(|at| script.vm.read(EVENTS + at)), [1, nth]);
        }
    }
}

#[test]
fn a_script_that_asks_for_no_input_is_told_none() {
    let _player = player();
    let wasm = script("", "", "", "");
    assert!(
        !link::link_for(&wasm, super::runtime::sharing())
            .unwrap()
            .has_device
    );
    let mut script = Script::load(&wasm, [64.0, 32.0], Assets::default()).unwrap();
    script.push(&EVENT);
    script.tell(&PLAIN, [64.0, 32.0]).unwrap();
    assert!(script.device.is_none());
}

/// By the player, places are on the stage however that is on the canvas.
#[test]
fn a_player_hands_input_to_its_script() {
    let mut player = player();
    // Draws a point of 8 by 8 where the event is, and the viewport's left edge at 0.
    let draws = format!(
        r#"{IMPORTS}
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
        (import "dotlottie:script/shape@0.1.0" "clear" (func $clear (param i32)))
        (import "dotlottie:script/shape@0.1.0" "rect" (func $rect (param i32 f32 f32 f32 f32 f32)))
        (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
        (global $node (mut i32) (i32.const 0))"#
    );
    let init =
        "(global.set $node (call $new (i32.const 1))) (call $add (call $root) (global.get $node))
        (call $fill (global.get $node) (i32.const 0xFF0000FF))";
    let update = "(call $event (i32.const 0) (i32.const 64))
        (if (i32.load (i32.const 64)) (then (call $clear (global.get $node))
            (call $rect (global.get $node) (f32.load (i32.const 76)) (f32.load (i32.const 80))
                (f32.const 8) (f32.const 8) (f32.const 0))))";
    let wasm = script(&draws, "", init, update);

    // A stage of 32 by 32 on 64 by 64: all is twice as large.
    player
        .set_layout(Layout::new(Fit::Contain, [0.5, 0.5]))
        .unwrap();
    player.load_script_data(&wasm, 32.0, 32.0).unwrap();
    let mut reds = |x: f32, y: f32| {
        player
            .script_device_event(&InputEvent {
                pointer: 0,
                x,
                y,
                ..EVENT
            })
            .unwrap();
        player.tick(16.0).unwrap();
        assert_eq!(player.script_error(), None);
        let red: Vec<_> = (0..64 * 64)
            .filter(|at| player.pixels()[*at] == 0xFF00_00FF)
            .map(|at| (at % 64, at / 64))
            .collect();
        (red.len(), red[0])
    };
    assert_eq!(reds(20.0, 40.0), (16 * 16, (20, 40)));
    assert_eq!(reds(2.0, 0.0), (16 * 16, (2, 0)));

    assert!(player
        .script_device_event(&InputEvent {
            x: f32::NAN,
            ..EVENT
        })
        .is_err());
    player.unload_script();
    player.script_device_event(&EVENT).unwrap();
}

/// By the player, it is what is drawn on, whatever the stage and the layout, from the first
/// frame of a canvas on.
#[test]
fn a_player_tells_its_script_how_many_pixels_there_are() {
    let mut player = player();
    let draws = format!(
        r#"{IMPORTS}
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
        (import "dotlottie:script/shape@0.1.0" "clear" (func $clear (param i32)))
        (import "dotlottie:script/shape@0.1.0" "rect" (func $rect (param i32 f32 f32 f32 f32 f32)))
        (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
        (global $node (mut i32) (i32.const 0))"#
    );
    let init =
        "(global.set $node (call $new (i32.const 1))) (call $add (call $root) (global.get $node))
        (call $fill (global.get $node) (i32.const 0xFF0000FF))";
    // An eighth of the pixels, as units of the stage.
    let update = "(call $canvas (i32.const 64))
        (call $clear (global.get $node))
        (call $rect (global.get $node) (f32.const 0) (f32.const 0)
            (f32.div (f32.load (i32.const 64)) (f32.const 8))
            (f32.div (f32.load (i32.const 68)) (f32.const 8)) (f32.const 0))";
    let wasm = script(&draws, "", init, update);

    player
        .set_layout(Layout::new(Fit::Contain, [0.0, 0.0]))
        .unwrap();
    player.load_script_data(&wasm, 32.0, 32.0).unwrap();
    // How large the canvas is, and the square: 8 by 8 units and 2 pixels to each, and so on.
    for (width, height, drawn) in [(64, 64, 16 * 16), (128, 64, 32 * 16), (32, 32, 4 * 4)] {
        player
            .set_sw_target(width, height, ColorSpace::ABGR8888)
            .unwrap();
        player.tick(16.0).unwrap();
        assert_eq!(player.script_error(), None);
        let pixels = &player.pixels()[..(width * height) as usize];
        let reds = pixels.iter().filter(|pixel| **pixel == 0xFF00_00FF);
        assert_eq!(reds.count(), drawn, "{width} by {height}");
    }
}
