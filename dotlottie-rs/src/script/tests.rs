use super::contract::{Function, Hook, How, Num, FUNCTIONS};
use super::{check, link, mailbox, Given, Script, ScriptError, LIMIT};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

const HOOKS: &str = r#"
    (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))"#;

pub(super) fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
    player
}

pub(super) fn script(imports: &str, more: &str, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module {imports} (memory (export "memory") 1 9) {more} {HOOKS}
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $a i32) (local $b i32) {body} drop))"#
    );
    wat::parse_str(text).unwrap()
}

pub(super) fn run(more: &str, body: &str) -> Result<u32, ScriptError> {
    run_within(LIMIT, more, body)
}

pub(super) fn run_within(limit: u32, more: &str, body: &str) -> Result<u32, ScriptError> {
    const AT: u32 = 60_000;

    let _player = player();
    let more = format!("{more} (func $answer (result i32) (local $a i32) (local $b i32) {body})");
    let body = format!("(i32.store (i32.const {AT}) (call $answer)) (i32.const 0)");
    let mut script = load_within(limit, &script("", &more, &body))?;
    script.update(0.0)?;

    Ok(script.vm.read(AT))
}

pub(super) fn load_within(limit: u32, wasm: &[u8]) -> Result<Script, ScriptError> {
    const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let given = Given {
        limit,
        ..Given::new(Assets::default())
    };

    Script::load_on(wasm, [1.0; 2], given, &PLAIN, [1.0; 2])
}

const NODES: &str = r#"
    (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
    (import "dotlottie:script/scene@0.1.0" "[method]node.set-position" (func $move (param i32 f32 f32)))
    (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
    (import "dotlottie:script/scene@0.1.0" "[resource-drop]node" (func $drop (param i32)))
    (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
    (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
    (import "dotlottie:script/shape@0.1.0" "set-path" (func $path (param i32 i32 i32 i32 i32)))"#;

fn run_nodes(body: &str) -> Result<bool, ScriptError> {
    let _player = player();
    Script::load(&script(NODES, "", body), [1.0, 1.0], Assets::default())?.update(0.0)
}

#[test]
fn a_linked_module_does_what_it_did() {
    for (more, body, answer) in [
        ("", "(i32.const 7)", 7),
        ("", "(i32.store (i32.const 0) (i32.const 9)) (i32.load (i32.const 0))", 9),
        ("(data (i32.const 8) \"\\2a\")", "(i32.load8_u offset=3 (i32.const 5))", 42),
        ("", "(memory.size)", 1),
        ("", "(drop (memory.grow (i32.const 2))) (memory.size)", 3),
        ("", "(memory.grow (i32.const 2))", 1),
        ("", "(memory.grow (i32.const 9))", u32::MAX),
        (
            "",
            "(memory.fill (i32.const 16) (i32.const 5) (i32.const 8))
             (memory.copy (i32.const 32) (i32.const 16) (i32.const 8))
             (i32.load8_u (i32.const 39))",
            5,
        ),
        (
            "",
            "(loop $l (local.set $a (i32.add (local.get $a) (i32.const 3)))
             (br_if $l (i32.lt_u (local.get $a) (i32.const 3000)))) (local.get $a)",
            3000,
        ),
        (
            "",
            "(v128.store (i32.const 64) (i32x4.splat (i32.const 6)))
             (i32x4.extract_lane 2 (v128.load (i32.const 64)))",
            6,
        ),
        (
            "(data $d \"\\01\\02\\03\")",
            "(memory.init $d (i32.const 100) (i32.const 1) (i32.const 2)) (i32.load16_u (i32.const 100))",
            0x0302,
        ),
    ] {
        assert_eq!(run(more, body), Ok(answer), "{body}");
    }
}

#[test]
fn no_access_reaches_the_mailbox() {
    for body in [
        "(i32.load (i32.const -4))",
        "(i32.load (i32.const -262144))",
        "(i32.load offset=4294967295 (i32.const 1))",
        "(i32.load offset=4294705152 (i32.const 0))",
        "(i32.store (i32.const -8) (i32.const 0)) (i32.const 0)",
        "(v128.store (i32.const -16) (v128.const i64x2 0 0)) (i32.const 0)",
        "(memory.fill (i32.const -262144) (i32.const 0) (i32.const 4)) (i32.const 0)",
        "(memory.copy (i32.const -262144) (i32.const 0) (i32.const 4)) (i32.const 0)",
        "(memory.copy (i32.const 0) (i32.const -262144) (i32.const 4)) (i32.const 0)",
    ] {
        assert!(matches!(run("", body), Err(ScriptError::Trap(_))), "{body}");
    }
}

#[test]
fn every_access_ends_with_the_memory() {
    let mut of: Vec<(String, u32)> = Vec::new();
    for (name, width) in [
        ("i32.load", 4),
        ("i64.load", 8),
        ("f32.load", 4),
        ("f64.load", 8),
        ("i32.load8_s", 1),
        ("i32.load8_u", 1),
        ("i32.load16_s", 2),
        ("i32.load16_u", 2),
        ("i64.load8_s", 1),
        ("i64.load8_u", 1),
        ("i64.load16_s", 2),
        ("i64.load16_u", 2),
        ("i64.load32_s", 4),
        ("i64.load32_u", 4),
        ("v128.load", 16),
        ("v128.load8x8_s", 8),
        ("v128.load8x8_u", 8),
        ("v128.load16x4_s", 8),
        ("v128.load16x4_u", 8),
        ("v128.load32x2_s", 8),
        ("v128.load32x2_u", 8),
        ("v128.load8_splat", 1),
        ("v128.load16_splat", 2),
        ("v128.load32_splat", 4),
        ("v128.load64_splat", 8),
        ("v128.load32_zero", 4),
        ("v128.load64_zero", 8),
    ] {
        of.push((
            format!("(drop ({name} offset=OFFSET (local.get $a)))"),
            width,
        ));
    }
    for (name, width) in [
        ("i32.store", 4),
        ("i64.store", 8),
        ("f32.store", 4),
        ("f64.store", 8),
        ("i32.store8", 1),
        ("i32.store16", 2),
        ("i64.store8", 1),
        ("i64.store16", 2),
        ("i64.store32", 4),
    ] {
        let ty = &name[..3];
        of.push((
            format!("({name} offset=OFFSET (local.get $a) ({ty}.const 7))"),
            width,
        ));
    }
    let vector = "(v128.const i64x2 1 2)";
    of.push((
        format!("(v128.store offset=OFFSET (local.get $a) {vector})"),
        16,
    ));
    for bits in [8, 16, 32, 64] {
        of.push((
            format!("(drop (v128.load{bits}_lane offset=OFFSET 1 (local.get $a) {vector}))"),
            bits / 8,
        ));
        of.push((
            format!("(v128.store{bits}_lane offset=OFFSET 1 (local.get $a) {vector})"),
            bits / 8,
        ));
    }

    let run = |access: &str, pages: u32, offset: u32, at: u32| {
        let access = access.replace("OFFSET", &offset.to_string());
        let body = format!(
            "(drop (memory.grow (i32.const {}))) (local.set $a (i32.const {})) {access} (i32.const 3)",
            pages - 1,
            at as i32
        );
        run("", &body)
    };
    for (access, width) in of {
        for pages in [1, 3] {
            let last = pages * 65_536 - width;
            for offset in [0, 1, 1000] {
                assert_eq!(
                    run(&access, pages, offset, last - offset),
                    Ok(3),
                    "{access}"
                );
                let past = run(&access, pages, offset, last - offset + 1);
                assert!(
                    matches!(past, Err(ScriptError::Trap(_))),
                    "{access}: {past:?}"
                );
            }
            for (offset, at) in [
                (0, u32::MAX),
                (u32::MAX, 1),
                (u32::MAX, u32::MAX),
                (1 << 31, 0),
            ] {
                let past = run(&access, pages, offset, at);
                assert!(
                    matches!(past, Err(ScriptError::Trap(_))),
                    "{access}: {past:?}"
                );
            }
        }
    }
}

#[test]
fn a_script_that_does_not_return_is_stopped() {
    for body in [
        "(loop $l (br $l)) (i32.const 0)",
        "(loop $l (drop (memory.grow (i32.const 0))) (br $l)) (i32.const 0)",
        "(loop $l (memory.fill (i32.const 0) (i32.const 0) (i32.const 65536)) (br $l)) (i32.const 0)",
    ] {
        assert_eq!(run("", body), Err(ScriptError::OutOfFuel), "{body}");
    }
    let recursion = "(func $f (call $f))";
    assert!(run(recursion, "(call $f) (i32.const 0)").is_err());
}

#[test]
fn what_is_dear_is_done_only_so_often_in_a_frame() {
    const AT: u32 = 60_000;
    let _player = player();
    for (dear, most) in [
        ("(drop (memory.grow (i32.const 0)))", 300_000),
        (
            "(memory.fill (i32.const 0) (i32.const 0) (i32.const 32768))",
            70_000,
        ),
        ("(call $many)", 500_000),
    ] {
        let more = format!("(func $many {})", "(local i64)".repeat(5_000));
        let body = format!(
            "(loop $l {dear} (i32.store (i32.const {AT}) (i32.add (i32.load (i32.const {AT})) (i32.const 1))) (br $l)) (i32.const 0)"
        );
        let mut script =
            Script::load(&script("", &more, &body), [1.0, 1.0], Assets::default()).unwrap();
        assert_eq!(script.update(0.0), Err(ScriptError::OutOfFuel), "{dear}");
        let times = script.vm.read(AT);
        assert!(times > 1_000 && times < most, "{dear}: {times}");
    }
}

#[test]
fn a_frame_has_room_for_a_thousand_million_instructions() {
    let add = "(local.set $b (i32.add (local.get $b) (local.get $a)))".repeat(20);
    let body = format!(
        "(loop $l {add} (br_if $l (i32.lt_u
            (local.tee $a (i32.add (local.get $a) (i32.const 1))) (i32.const 12000000))))
        (local.get $a)"
    );
    assert_eq!(run("", &body), Ok(12_000_000));
}

fn rounds(count: u32) -> String {
    format!(
        "(loop $l (br_if $l (i32.ne (i32.const {count})
            (local.tee $a (i32.add (local.get $a) (i32.const 1))))))
            (memory.fill (i32.const 0) (i32.const 0) (i32.const 32)) (local.get $a)"
    )
}

#[test]
fn a_script_computes_for_as_long_as_the_app_says() {
    let stopped = Err(ScriptError::OutOfFuel);
    let long = rounds(300_000_000);
    assert_eq!(run("", &long), stopped);
    assert_eq!(run_within(1 << 30, "", &long), Ok(300_000_000));
    assert_eq!(run_within(u32::MAX, "", &long), Ok(300_000_000));
    assert_eq!(run_within(0, "", &long), Ok(300_000_000));

    let short = rounds(1_000);
    assert_eq!(run_within(1_100, "", &short), Ok(1_000));
    assert_eq!(run_within(900, "", &short), stopped);
}

#[test]
fn a_limit_may_change_while_a_script_runs() {
    let _player = player();
    let wasm = script("", "", &rounds(1_000));
    let mut script = load_within(1_100, &wasm).unwrap();
    for _ in 0..3 {
        assert_eq!(script.update(0.0), Ok(false));
    }
    script.set_limit(0);
    assert_eq!(script.update(0.0), Ok(false));
    script.set_limit(900);
    assert_eq!(script.update(0.0), Err(ScriptError::OutOfFuel));

    let mut free = load_within(0, &wasm).unwrap();
    free.set_limit(900);
    assert_eq!(free.update(0.0), Ok(false));
}

#[test]
fn an_init_that_does_not_return_is_stopped() {
    let wasm = wat::parse_str(
        r#"(module (memory (export "memory") 1)
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
                (loop $l (br $l)))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#,
    );
    let _player = player();
    let loaded = load_within(LIMIT, &wasm.unwrap());
    assert_eq!(loaded.err(), Some(ScriptError::OutOfFuel));
}

#[test]
fn what_the_linker_adds_has_no_name_in_a_script() {
    for (more, body) in [
        ("", "(global.get 0)"),
        ("", "(global.set 0 (i32.const 1)) (i32.const 0)"),
        ("(global (mut i32) (i32.const 0))", "(global.get 1)"),
        ("", "(call 2 (i32.const 9)) (i32.const 0)"),
    ] {
        let text = format!(
            r#"(module (memory (export "memory") 1) {more} {HOOKS}
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) {body} drop))"#
        );
        let wasm = wat::parse_str(text).unwrap();
        assert!(
            matches!(
                link::link(&wasm, link::Sharing::Imported { is_shared: false }, true),
                Err(ScriptError::Unsupported(_))
            ),
            "{body}"
        );
    }
    let table = r#"(table 1 funcref) (elem (i32.const 0) func 2)"#;
    let wasm = script("", table, "(i32.const 0)");
    assert!(matches!(
        link::link(&wasm, link::Sharing::Imported { is_shared: false }, true),
        Err(ScriptError::Unsupported(_))
    ));
    let text = format!(
        r#"(module (memory (export "memory") 1) {HOOKS}
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) (result i32)
            (i32.const 0)))"#
    );
    assert_eq!(
        link::link(
            &wat::parse_str(text).unwrap(),
            link::Sharing::Imported { is_shared: false },
            true
        )
        .err(),
        Some(ScriptError::Unsupported(
            "a hook of another type than the contract's"
        ))
    );
    let taken = r#"(global (export "dotlottie:fuel") i32 (i32.const 0))"#;
    let wasm = script("", taken, "(i32.const 0)");
    assert!(matches!(
        link::link(&wasm, link::Sharing::Imported { is_shared: false }, true),
        Err(ScriptError::Unsupported(_))
    ));
}

#[test]
fn a_module_that_is_not_a_script_is_refused() {
    let load = |wasm: &[u8]| {
        check::check(wasm).and_then(|()| {
            link::link(wasm, link::Sharing::Imported { is_shared: false }, true).map(drop)
        })
    };

    assert!(matches!(load(b"not wasm"), Err(ScriptError::Malformed(_))));
    assert!(matches!(
        load(b"\0asm\x0d\0\x01\0"),
        Err(ScriptError::Unsupported(_))
    ));
    let empty = wat::parse_str("(module)").unwrap();
    assert!(matches!(load(&empty), Err(ScriptError::MissingExport(_))));
    let unknown = script(r#"(import "env" "f" (func))"#, "", "(i32.const 0)");
    assert_eq!(
        load(&unknown),
        Err(ScriptError::UnknownImport("env#f".into()))
    );
    let mistyped = r#"(import "dotlottie:script/scene@0.1.0" "root" (func (param i32)))"#;
    let mistyped = script(mistyped, "", "(i32.const 0)");
    assert!(matches!(load(&mistyped), Err(ScriptError::Unsupported(_))));
}

#[test]
fn a_broken_module_does_not_panic_the_linker() {
    let good = script(
        NODES,
        "(table 2 funcref) (elem (i32.const 0) func $new) (data (i32.const 8) \"abc\")",
        "(call $fill (call $new (i32.const 1)) (i32.const 5))
         (memory.fill (i32.const 16) (i32.const 5) (i32.const 8))
         (i32x4.extract_lane 2 (v128.load (i32.const 64)))",
    );
    let load =
        |wasm: &[u8]| {
            drop(check::check(wasm).and_then(|()| {
                link::link(wasm, link::Sharing::Imported { is_shared: false }, true)
            }))
        };
    for len in 0..good.len() {
        load(&good[..len]);
    }
    let mut broken = good.clone();
    for at in 0..good.len() {
        for bits in [0x01, 0x40, 0x7f, 0x80, 0xff] {
            broken[at] = good[at] ^ bits;
            load(&broken);
        }
        broken[at] = good[at];
    }
}

#[test]
fn a_node_ends_with_its_last_holder() {
    run_nodes(
        "(call $add (call $root) (local.tee $a (call $new (i32.const 1))))
         (call $drop (local.get $a))
         (call $move (local.get $a) (f32.const 1) (f32.const 2)) (i32.const 1)",
    )
    .unwrap();
    let ended = run_nodes(
        "(call $drop (local.tee $a (call $new (i32.const 1))))
         (call $move (local.get $a) (f32.const 1) (f32.const 2)) (i32.const 1)",
    );
    assert!(matches!(ended, Err(ScriptError::Refused(_))), "{ended:?}");
}

#[test]
fn a_bad_call_stops_the_script() {
    for body in [
        "(call $new (i32.const 9))",
        "(call $fill (call $root) (i32.const 0)) (i32.const 0)",
        "(call $add (call $root) (call $root)) (i32.const 0)",
        "(call $move (i32.const 0) (f32.const 0) (f32.const 0)) (i32.const 0)",
        "(call $move (i32.const 4096) (f32.const 0) (f32.const 0)) (i32.const 0)",
        "(call $move (call $root) (f32.const nan) (f32.const 0)) (i32.const 0)",
        "(call $move (call $root) (f32.const 0) (f32.const -inf)) (i32.const 0)",
        "(i32.store8 (i32.const 0) (i32.const 4))
         (call $path (call $new (i32.const 1)) (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 0))
         (i32.const 0)",
        "(i32.store8 (i32.const 0) (i32.const 1))
         (call $path (call $new (i32.const 1)) (i32.const 0) (i32.const 1) (i32.const 0) (i32.const 0))
         (i32.const 0)",
        "(local.set $a (call $new (i32.const 0))) (local.set $b (call $new (i32.const 0)))
         (call $add (local.get $a) (local.get $b)) (call $add (local.get $b) (local.get $a))
         (i32.const 0)",
    ] {
        let ran = run_nodes(body);
        assert!(matches!(ran, Err(ScriptError::Refused(_))), "{ran:?} {body}");
    }
}

#[test]
fn no_export_means_something_to_the_engine() {
    const AT: u32 = 60_000;

    let mut more = String::from(
        "(global (mut i32) (i32.const 4096))
         (global (export \"__data_end\") i32 (i32.const 1024))
         (global (export \"__heap_base\") i32 (i32.const 4096))
         (func (export \"malloc\") (param i32) (result i32) unreachable)
         (func (export \"free\") (param i32) unreachable)",
    );
    more += "(global $runs (mut i32) (i32.const 0))
         (func (export \"_initialize\")
            (global.set $runs (i32.add (global.get $runs) (i32.const 1))))";
    for name in ["_start", "__post_instantiate", "__wasm_call_ctors"] {
        more += &format!("(func (export \"{name}\") unreachable)");
    }
    more += "(func $declared (export \"declared\")) (func (drop (ref.func $declared)))";
    let body = format!(
        "(global.set 0 (i32.const 8192)) (i32.store (i32.const {AT}) (global.get $runs)) (i32.const 0)"
    );
    let _player = player();
    let mut script =
        Script::load(&script("", &more, &body), [1.0, 1.0], Assets::default()).unwrap();
    script.update(0.0).unwrap();
    assert_eq!(script.vm.read(AT), 1);

    let answers = "(func $start (result i64 i64) (i64.const -1) (i64.const -1)) (start $start)";
    let wasm = self::script("", answers, "(i32.const 0)");
    let refused = Script::load(&wasm, [1.0, 1.0], Assets::default());
    assert!(matches!(refused, Err(ScriptError::Unsupported(_))));

    let takes = "(func (export \"_initialize\") (param i32))";
    let refused = Script::load(
        &self::script("", takes, "(i32.const 0)"),
        [1.0, 1.0],
        Assets::default(),
    );
    assert!(matches!(refused, Err(ScriptError::Unsupported(_))));
}

fn every_function() -> (String, Vec<(&'static Function, Vec<&'static str>)>) {
    let type_of = |num: &Num| match num {
        Num::I32 => "i32",
        Num::F32 => "f32",
    };
    let mut imports = String::new();
    let functions = FUNCTIONS.iter().enumerate().map(|(nth, function)| {
        let flat = function.params.iter().flat_map(|param| param.flat());
        let types: Vec<_> = flat.map(type_of).collect();
        let result = function.result.as_ref().map(type_of);
        imports += &format!(
            "(import \"dotlottie:script/{}@0.1.0\" \"{}\" (func $f{nth} (param {}) (result {})))",
            function.interface,
            function.name,
            types.join(" "),
            result.unwrap_or_default(),
        );
        (function, types)
    });
    let functions = functions.collect();
    imports += r#"(func (export "dotlottie:script/work@0.1.0#job") (param i32))
        (func (export "dotlottie:script/inbox@0.1.0#message") (param i32 i32))
        (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) (i32.const 0))"#;

    (imports, functions)
}

fn call_of(nth: usize, function: &Function, args: &str) -> String {
    let call = format!("{args} (call $f{nth})");
    match function.result {
        Some(_) => format!("{call} (drop)"),
        None => call,
    }
}

#[cfg(script_wamr)]
#[test]
fn the_engine_runs_a_call_as_one() {
    let (imports, functions) = every_function();
    let mut body = String::new();
    let (mut calls, mut with_lists) = (0, 0);
    for (nth, (function, types)) in functions.iter().enumerate() {
        let args: String = types.iter().map(|of| format!("({of}.const 0)")).collect();
        body += &format!("(loop {})", call_of(nth, function, &args));
        match function.how {
            How::Tape | How::Set if types.len() > function.params.len() => with_lists += 1,
            How::Tape | How::Set | How::New | How::Ask | How::Copy => calls += 1,
            How::Take => calls += 2,
            How::Peek | How::Get | How::Changed | How::Root | How::Same => {}
        }
    }
    let wasm = script(&imports, "", &format!("{body} (i32.const 0)"));
    let _player = player();
    super::runtime::counts::merged();
    let _ = load_within(0, &wasm);
    calls += 1;
    assert_eq!(super::runtime::counts::merged(), [0, calls, with_lists]);

    let _ = Script::load(&wasm, [1.0, 1.0], Assets::default());
    let burns = 5 + functions.len() as u32;
    assert_eq!(super::runtime::counts::merged(), [burns, calls, with_lists]);
}

#[test]
fn a_local_set_right_before_a_call_is_set() {
    let (imports, functions) = every_function();
    let _player = player();
    for (nth, (function, types)) in functions.iter().enumerate() {
        let args: String = types.iter().map(|of| format!("({of}.const 0)")).collect();
        for sets in [
            "(local.set $a (i32.const 7))",
            "(local.set $a (i32.add (i32.const 3) (local.tee $b (i32.const 4))))",
            "(i32.const 7) (i32.const 1) (local.set $b) (local.set $a)",
        ] {
            let call = call_of(nth, function, &format!("{args} {sets}"));
            let body = format!(
                "{call} (if (i32.ne (local.get $a) (i32.const 7)) (then unreachable)) (i32.const 0)"
            );
            let wasm = script(&imports, "", &body);
            let ran = Script::load(&wasm, [1.0, 1.0], Assets::default())
                .and_then(|mut script| script.update(0.0));
            let is_lost = matches!(ran, Err(ScriptError::Trap(_)));
            assert!(!is_lost, "{} after {sets}: {ran:?}", function.name);
        }
    }
}

#[test]
fn a_loop_counts_across_calls() {
    let imports = r#"
        (import "dotlottie:script/system@0.1.0" "seed" (func $seed (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.set-opacity" (func $fade (param i32 f32)))"#;
    let _player = player();
    let body = "(local $n i32) (local $x f32)
        (local.set $n (call $new (i32.const 0)))
        (loop $l
            (local.set $a (i32.add (local.get $a) (i32.const 1)))
            (local.set $b (i32.add (local.get $b) (i32.and (call $seed) (i32.const 0))))
            (local.get $n) (f32.const 0.5)
            (local.set $x (f32.add (local.get $x) (f32.const 1)))
            (call $fade)
            (br_if $l (i32.lt_u (local.get $a) (i32.const 1000))))
        (if (f32.ne (local.get $x) (f32.const 1000)) (then unreachable))
        (i32.const 0)";
    let ran = Script::load(&script(imports, "", body), [1.0, 1.0], Assets::default())
        .and_then(|mut script| script.update(0.0));
    assert!(ran.is_ok(), "{ran:?}");
}

#[test]
fn a_call_that_is_never_made_needs_no_arguments() {
    let (imports, functions) = every_function();
    let _player = player();
    for (nth, (function, _)) in functions.iter().enumerate() {
        let call = call_of(nth, function, "");
        let body = format!(
            "(block (br 0) {call})
             (if (i32.const 0) (then unreachable {call}))
             (if (i32.const 0) (then (return (i32.const 0)) {call}))
             (i32.const 0)"
        );
        let wasm = script(&imports, "", &body);
        let ran = Script::load(&wasm, [1.0, 1.0], Assets::default())
            .and_then(|mut script| script.update(0.0));
        assert!(ran.is_ok(), "{}: {ran:?}", function.name);
    }
}

#[test]
fn a_call_without_its_arguments_is_refused() {
    let (imports, functions) = every_function();
    let _player = player();
    let is_refused = |function: &Function, body: &str| {
        let wasm = script(&imports, "", &format!("{body} (i32.const 0)"));
        let loaded = Script::load(&wasm, [1.0, 1.0], Assets::default()).err();
        let is_refused = matches!(loaded, Some(ScriptError::Compile(_)));
        assert!(is_refused, "{}: {loaded:?} {body}", function.name);
    };
    for (nth, (function, types)) in functions.iter().enumerate() {
        if function.how == How::Same {
            continue;
        }
        let args: Vec<_> = types.iter().map(|of| format!("({of}.const 0)")).collect();
        for at in 0..args.len() {
            let with = |arg: &str| {
                let mut args = args.clone();
                args[at] = arg.into();
                call_of(nth, function, &args.concat())
            };
            is_refused(function, &with(""));
            for of in ["i32", "f32", "i64", "f64"] {
                if of != types[at] {
                    is_refused(function, &with(&format!("({of}.const 0)")));
                }
            }
            is_refused(function, &with("(v128.const i64x2 0 0)"));
        }
        if !args.is_empty() {
            let call = call_of(nth, function, "");
            is_refused(function, &format!("{} (block {call})", args.concat()));
        }
    }
}

#[test]
fn all_of_a_vector_is_there_after_a_call() {
    let each = |what: fn(usize) -> String| (0..10).map(what).collect::<String>();
    let locals = each(|nth| format!("(local $v{nth} v128)"));
    let set = each(|nth| {
        let value = format!("(i32.add (local.get $n) (i32.const {}))", 100 * nth);
        format!("(local.set $v{nth} (i32x4.splat {value}))")
    });
    let add = each(|nth| format!("(i32x4.extract_lane 3 (local.get $v{nth})) (i32.add)"));
    let more = format!(
        "(func $sum (param $n i32) (result i32) {locals} {set}
            (if (result i32) (local.get $n)
                (then (call $sum (i32.sub (local.get $n) (i32.const 1))))
                (else (i32.const 0)))
            {add})"
    );
    assert_eq!(run(&more, "(call $sum (i32.const 3))"), Ok(4 * 4500 + 60));
}

#[test]
fn a_module_may_have_what_the_contract_says() {
    const TABLE: &str = "(type $f (func (result i32)))
        (func $two (type $f) (i32.const 2)) (func $three (type $f) (i32.const 3))
        (elem declare func $two $three)";
    let grown = format!("{TABLE} (table 1 65536 funcref) (elem (i32.const 0) $two)");
    let full = format!("{TABLE} (table 65536 65536 funcref) (elem (i32.const 65535) $three)");
    let passive =
        format!("{TABLE} (table 9 funcref) (elem $e funcref (ref.null func) (ref.func $three))");
    for (more, body, answer) in [
        (
            "(func $pair (result i32 i32) (i32.const 40) (i32.const 2))",
            "(call $pair) (block (param i32 i32) (result i32) (i32.add))",
            42,
        ),
        ("", "(i32.extend8_s (i32.const 0xFF))", u32::MAX),
        ("", "(i32.trunc_sat_f32_u (f32.const 1e20))", u32::MAX),
        (
            &grown,
            "(table.grow (ref.func $three) (i32.const 65535))",
            1,
        ),
        (
            &grown,
            "(drop (table.grow (ref.func $three) (i32.const 65535)))
             (call_indirect (type $f) (i32.const 65535))",
            3,
        ),
        (
            &grown,
            "(table.grow (ref.func $two) (i32.const 65536))",
            u32::MAX,
        ),
        (&full, "(call_indirect (type $f) (i32.const 65535))", 3),
        (
            "(table 1 100000 funcref)",
            "(table.grow (ref.null func) (i32.const 65536))",
            u32::MAX,
        ),
        (
            "(table 1 funcref)",
            "(table.grow (ref.null func) (i32.const 65535))",
            1,
        ),
        (
            &passive,
            "(table.init $e (i32.const 4) (i32.const 0) (i32.const 2))
             (i32.add (ref.is_null (table.get (i32.const 4)))
                (call_indirect (type $f) (i32.const 5)))",
            4,
        ),
        (
            "(global $v v128 (v128.const i32x4 1 2 3 4)) (global $f funcref (ref.null func))",
            "(i32x4.extract_lane 3 (global.get $v))",
            4,
        ),
    ] {
        assert_eq!(run(more, body), Ok(answer), "{body}");
    }
}

#[test]
fn what_not_every_engine_has_is_refused() {
    for (more, body) in [
        ("(global i32 (i32.add (i32.const 1) (i32.const 2)))", ""),
        (
            "(global $a i32 (i32.const 1)) (global i32 (global.get $a))",
            "",
        ),
        (
            "(data (offset (i32.add (i32.const 1) (i32.const 2))) \"a\")",
            "",
        ),
        (
            "(table 9 funcref) (elem (offset (i32.mul (i32.const 1) (i32.const 2))) func)",
            "",
        ),
        ("(func (param externref))", ""),
        ("(func (result externref) (unreachable))", ""),
        ("(func (local externref))", ""),
        ("(global externref (ref.null extern))", ""),
        ("(table 1 externref)", ""),
        ("(elem externref (ref.null extern))", ""),
        ("", "(drop (ref.is_null (ref.null extern)))"),
        ("", "(drop (select (result externref) (unreachable)))"),
        ("(type (struct (field i32)))", ""),
        ("(type (array i32))", ""),
        ("(func (param (ref func)))", ""),
        ("(func (param anyref))", ""),
        ("(table 1 funcref) (table 1 funcref)", ""),
        ("(table i64 1 funcref)", ""),
        ("(table 65537 funcref)", ""),
        ("(memory 1)", ""),
        ("(tag)", ""),
        ("(start 0)", "(unreachable)"),
        ("", "(drop (i32.atomic.load (i32.const 0)))"),
        ("", "(atomic.fence)"),
        (
            "",
            "(drop (i32x4.relaxed_trunc_f32x4_s (v128.const i64x2 0 0)))",
        ),
        ("(func $f (return_call $f))", ""),
        ("", "(block (try_table))"),
        (
            "",
            "(i64.add128 (i64.const 0) (i64.const 0) (i64.const 0) (i64.const 0)) (drop) (drop)",
        ),
    ] {
        let _player = player();
        let wasm = script("", more, &format!("{body} (i32.const 0)"));
        let ran = Script::load(&wasm, [1.0, 1.0], Assets::default()).err();
        assert!(
            matches!(
                ran,
                Some(ScriptError::Unsupported(_) | ScriptError::Malformed(_))
            ),
            "{more} {body}: {ran:?}"
        );
    }
}

#[test]
fn what_is_imported_is_only_called() {
    const NOW: &str =
        r#"(import "dotlottie:script/system@0.1.0" "seed" (func $seed (result i32)))"#;
    let _player = player();
    let load = |more: &str, body: &str| {
        let wasm = script(NOW, more, body);
        Script::load(&wasm, [1.0, 1.0], Assets::default()).err()
    };
    for (more, body) in [
        (
            "(table 1 funcref) (elem (i32.const 0) $seed)",
            "(i32.const 0)",
        ),
        (
            "(table 1 funcref) (elem (i32.const 0) funcref (ref.func $seed))",
            "(i32.const 0)",
        ),
        (
            "(elem declare func $seed)",
            "(ref.is_null (ref.func $seed))",
        ),
        ("(global funcref (ref.func $seed))", "(i32.const 0)"),
    ] {
        let refused = ScriptError::Unsupported("an imported function that is not only called");
        assert_eq!(load(more, body), Some(refused), "{more}");
    }
    let wrapped =
        "(func $own (result i32) (call $seed)) (table 1 funcref) (elem (i32.const 0) $own)";
    assert_eq!(
        load(wrapped, "(call_indirect (result i32) (i32.const 0))"),
        None
    );
}

#[test]
fn a_deep_stack_is_taken() {
    let (deep, drops) = ("(i32.const 1)".repeat(4000), "(drop)".repeat(4000));
    assert_eq!(run("", &format!("{deep} {drops} (i32.const 3)")), Ok(3));
}

#[test]
fn a_list_outside_the_memory_stops_the_script() {
    for (at, len) in [
        (65_536_u32, 2_u32),
        (65_532, 2),
        (0, 0x8000),
        (0, 0x0fff_ffff),
        (0, 0x4000_0000),
        (0, u32::MAX),
        (0u32.wrapping_sub(mailbox::SIZE), 2),
        (0u32.wrapping_sub(4), 2),
    ] {
        let (at, len) = (at as i32, len as i32);
        let ran = run_nodes(&format!(
            "(call $path (call $new (i32.const 1)) (i32.const 0) (i32.const 0)
                (i32.const {at}) (i32.const {len})) (i32.const 0)"
        ));
        let is_stopped = matches!(
            ran,
            Err(ScriptError::Refused(_) | ScriptError::Trap(_) | ScriptError::OutOfFuel)
        );
        assert!(is_stopped, "{at} {len}: {ran:?}");
    }
    let imports = r#"
        (import "dotlottie:script/paint@0.1.0" "[static]gradient.linear" (func $new (param f32 f32 f32 f32) (result i32)))
        (import "dotlottie:script/paint@0.1.0" "[method]gradient.set-stops" (func $stops (param i32 i32 i32)))"#;
    let run = |at: u32, len: u32| {
        let _player = player();
        let (at, len) = (at as i32, len as i32);
        let body = format!(
            "(call $stops (call $new (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 0))
                (i32.const {at}) (i32.const {len})) (i32.const 0)"
        );
        Script::load(&script(imports, "", &body), [1.0, 1.0], Assets::default())?.update(0.0)
    };
    assert!(run(65_520, 2).is_ok());
    for (at, len) in [
        (65_536, 1),
        (65_532, 1),
        (65_528, 2),
        (0, 17),
        (0, 0x2000),
        (0, 0x1fff_ffff),
        (0, 0x2000_0000),
        (0, 0x2000_0001),
        (0, u32::MAX),
        (0u32.wrapping_sub(mailbox::SIZE), 1),
        (0u32.wrapping_sub(4), 1),
    ] {
        let ran = run(at, len);
        let is_stopped = matches!(
            ran,
            Err(ScriptError::Refused(_) | ScriptError::Trap(_) | ScriptError::OutOfFuel)
        );
        assert!(is_stopped, "{at} {len}: {ran:?}");
    }
}

#[test]
fn a_path_of_any_length_is_passed() {
    let _player = player();
    let fits = (mailbox::TAPE_LEN - 16) / 9;
    for lines in [0, 1, 2, 3, 4, 5, fits - 4, fits, fits + 4, 40_000] {
        for last in [2, 9] {
            let first = if lines == 0 && last == 9 { 9 } else { 1 };
            let body = format!(
                "(drop (memory.grow (i32.const 8)))
                 (memory.fill (i32.const 0) (i32.const 2) (i32.const {lines}))
                 (i32.store8 (i32.const {lines}) (i32.const {last}))
                 (i32.store8 (i32.const 0) (i32.const {first}))
                 (call $path (call $new (i32.const 1)) (i32.const 0) (i32.const {})
                    (i32.const 65536) (i32.const {})) (i32.const 0)",
                lines + 1,
                2 * (lines + 1),
            );
            let wasm = script(NODES, "", &body);
            let ran = Script::load(&wasm, [1.0, 1.0], Assets::default())
                .unwrap()
                .update(0.0);
            assert_eq!(ran.is_ok(), last == 2, "{lines}: {ran:?}");
        }
    }
}

#[test]
fn a_full_tape_and_spent_ids_are_not_noticed() {
    let nodes = 3 * mailbox::MAX_IDS;
    let moves = mailbox::TAPE_LEN / 8;
    run_nodes(&format!(
        "(loop $l
            (call $add (call $root) (local.tee $b (call $new (i32.const 1))))
            (local.set $a (i32.add (local.get $a) (i32.const 1)))
            (br_if $l (i32.lt_u (local.get $a) (i32.const {nodes}))))
         (local.set $a (i32.const 0))
         (loop $m
            (call $move (local.get $b) (f32.convert_i32_u (local.get $a)) (f32.const 0))
            (local.set $a (i32.add (local.get $a) (i32.const 1)))
            (br_if $m (i32.lt_u (local.get $a) (i32.const {moves}))))
         (i32.const 1)"
    ))
    .unwrap();
}

#[test]
fn a_script_of_too_many_nodes_is_told_so() {
    let ran = run_nodes("(loop $l (drop (call $new (i32.const 0))) (br $l)) (i32.const 0)");
    let Err(ScriptError::Refused(why)) = ran else {
        panic!("{ran:?}");
    };
    assert!(why.contains("nodes"), "{why}");
}

#[test]
fn the_contract_is_the_wit() {
    use wit_parser::{
        abi::{AbiVariant, WasmType},
        Resolve, WorldItem,
    };

    let mut resolve = Resolve::default();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/wit");
    let (package, _) = resolve.push_dir(path).unwrap();
    let worlds: Vec<_> = ["script", "with-jobs", "with-workers"]
        .into_iter()
        .map(|name| resolve.select_world(&[package], Some(name)).unwrap())
        .collect();
    let num = |ty: &WasmType| match ty {
        WasmType::I32 | WasmType::Pointer | WasmType::Length => Num::I32,
        WasmType::F32 => Num::F32,
        _ => panic!("a number that is not an i32 or an f32"),
    };
    let mut interfaces: Vec<_> = worlds
        .iter()
        .flat_map(|world| resolve.worlds[*world].imports.values())
        .filter_map(|item| match item {
            WorldItem::Interface { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    interfaces.sort_unstable();
    interfaces.dedup();
    let mut found = 0;
    for id in interfaces {
        let interface = &resolve.interfaces[id];
        for function in interface.functions.values() {
            let signature = resolve.wasm_signature(worlds[0], AbiVariant::GuestImport, function);
            let params: Vec<_> = signature.params.iter().map(num).collect();
            assert!(
                params.len() <= 8 && signature.results.len() <= 1,
                "{}",
                function.name
            );
            let listed = FUNCTIONS.iter().find(|listed: &&Function| {
                Some(listed.interface) == interface.name.as_deref() && listed.name == function.name
            });
            let listed = listed.unwrap_or_else(|| panic!("{} is not there", function.name));
            found += 1;
            let flat = listed.params.iter().flat_map(|param| param.flat());
            assert!(flat.eq(&params), "{}", function.name);
            assert_eq!(
                listed.result,
                signature.results.first().map(num),
                "{}",
                function.name
            );
        }
    }
    let of_resources = |function: &&Function| function.name.starts_with("[resource-drop]");
    assert_eq!(
        found + FUNCTIONS.iter().filter(of_resources).count(),
        FUNCTIONS.len()
    );
    for function in FUNCTIONS {
        let answers = function.result.is_some();
        assert!(!answers || function.how != How::Tape, "{}", function.name);
    }
    assert_eq!(
        Hook::of("dotlottie:script/lifecycle@0.1.0#init"),
        Some(Hook::Init)
    );
}

#[test]
fn a_script_without_stack_is_stopped() {
    let count = 64;
    let params = "f64 ".repeat(count);
    let get: String = (0..count)
        .map(|nth| format!("(local.get {nth}) "))
        .collect();
    let sum = "f64.add ".repeat(count);
    let imports = format!(
        r#"{NODES} (import "dotlottie:script/shape@0.1.0" "set-dash"
            (func $dash (param i32 i32 i32 f32)))"#
    );
    let deep = format!(
        "(global $node (mut i32) (i32.const 0))
         (func $deep (param {params}) (result f64)
            (call $dash (global.get $node) (i32.const 0) (i32.const {}) (f32.const 0))
            (call $deep {get}) {get} {sum})",
        mailbox::TAPE_LEN / 4,
    );
    let body = format!(
        "(drop (memory.grow (i32.const 8)))
         (global.set $node (call $new (i32.const 1)))
         (drop (call $deep {})) (i32.const 0)",
        "(f64.const 1) ".repeat(count),
    );
    let _player = player();
    let wasm = script(&imports, &deep, &body);
    let run = || {
        let mut script = Script::load(&wasm, [1.0, 1.0], Assets::default()).unwrap();
        let ran = script.vm.update(0.0, i32::MAX);
        assert!(matches!(ran, Err(ScriptError::Trap(_))), "{ran:?}");
    };
    run();
    std::thread::scope(|scope| {
        let small = std::thread::Builder::new().stack_size(512 << 10);
        small.spawn_scoped(scope, run).unwrap().join().unwrap();
    });
}

#[test]
fn a_function_has_as_many_locals_as_the_contract_says() {
    for (ty, constant, most) in [
        ("i32", "i32.const 1", 10_000),
        ("funcref", "ref.null func", 5_000),
        ("i64", "i64.const 1", 5_000),
        ("v128", "v128.const i64x2 1 1", 2_500),
    ] {
        let ran = |count: usize| {
            let (locals, last) = (format!("{ty} ").repeat(count), count - 1);
            let more = format!(
                "(func $one (param {ty}) (result i32) (i32.const 3))
                 (func $many (result i32) (local {locals})
                    (local.set {last} ({constant})) (call $one (local.get {last})))"
            );
            run(&more, "(call $many)")
        };
        assert_eq!(ran(most), Ok(3), "{ty}");
        assert!(
            matches!(ran(most + 1), Err(ScriptError::Unsupported(_))),
            "{ty}"
        );
    }
}
