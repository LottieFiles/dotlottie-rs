//! What an app and a script share, by scripts that read and set it.

use std::ffi::CStr;

use super::contract::{Num, FUNCTIONS};
use super::inputs::{Inputs, Kind};
use super::{Given, InputValue, Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// One of each kind, so that the number of each is that of its kind, and a second text.
const ALL: [(&CStr, InputValue<'static>); 8] = [
    (c"number", InputValue::Number(1.5)),
    (c"boolean", InputValue::Boolean(true)),
    (c"color", InputValue::Color(0x1122_3344)),
    (c"choice", InputValue::Choice(7)),
    (c"text", InputValue::Text("é")),
    (c"trigger", InputValue::Trigger(0)),
    (c"numbers", InputValue::Numbers(&[1.0, 2.0])),
    (c"other", InputValue::Text("")),
];
const NUMBER: u32 = 0;
const TEXT: u32 = 4;
const TRIGGER: u32 = 5;
const NUMBERS: u32 = 6;

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
    player
}

/// Every function of the interface, by its own name.
fn imports() -> String {
    let num = |num: &Num| if *num == Num::I32 { "i32 " } else { "f32 " };
    let own = FUNCTIONS.iter().filter(|of| of.interface == "inputs");

    own.map(|of| {
        let flat = of.params.iter().flat_map(|param| param.flat());
        format!(
            r#"(import "dotlottie:script/inputs@0.1.0" "{0}" (func ${0} (param {1}) (result {2})))"#,
            of.name,
            flat.map(num).collect::<String>(),
            of.result.as_ref().map(num).unwrap_or_default(),
        )
    })
    .collect()
}

/// Gives out its memory from 100,000 on, one after the other, with 16 bytes of 0xEE
/// after each.
const REALLOC: &str = r#"
    (global $top (mut i32) (i32.const 100000))
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) (local $at i32)
        (local.set $at (global.get $top))
        (memory.fill (i32.add (local.get $at) (local.get 3)) (i32.const 0xEE) (i32.const 16))
        (global.set $top (i32.and (i32.const -4)
            (i32.add (i32.const 19) (i32.add (local.get $at) (local.get 3)))))
        (local.get $at))"#;

/// What a script knows one of [`ALL`] by.
fn id(number: u32) -> u32 {
    ALL[number as usize].1.kind().tag() | number
}

/// A module that says `(input 0)` for the id of the first of [`ALL`], and so on.
fn parse(text: String) -> Vec<u8> {
    let text = (0..ALL.len() as u32).fold(text, |text, number| {
        let id = format!("(i32.const {})", id(number));
        text.replace(&format!("(input {number})"), &id)
    });

    wat::parse_str(text).unwrap()
}

fn wasm(more: &str, init: &str, update: &str) -> Vec<u8> {
    parse(format!(
        r#"(module {} (memory (export "memory") 40 40) {more}
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) {init})
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) {update}))"#,
        imports()
    ))
}

fn inputs() -> Box<Inputs> {
    let mut inputs = Box::<Inputs>::default();
    for (id, value) in ALL {
        assert!(inputs.add(id, value, false));
    }
    inputs
}

fn load_with(wasm: &[u8], inputs: Box<Inputs>) -> Result<Script, ScriptError> {
    let given = Given {
        inputs,
        ..Given::new(Assets::default())
    };
    Script::load_on(wasm, [1.0; 2], given, &PLAIN, [1.0; 2])
}

fn load(init: &str, update: &str) -> Script {
    load_with(&wasm(REALLOC, init, update), inputs()).unwrap()
}

fn next(script: &mut Script) -> Result<(), ScriptError> {
    script.tell(&PLAIN, [1.0; 2])?;
    script.update(0.0).map(drop)
}

fn set(script: &mut Script, number: u32, value: InputValue<'_>) {
    script.inputs_mut().unwrap().set(number, value).unwrap();
}

/// All the app hears of, by what it is.
fn heard(script: &mut Script) -> Vec<(u32, String)> {
    let inputs = script.inputs_mut().unwrap();
    std::iter::from_fn(|| {
        let (number, times) = inputs.poll()?;
        let value = inputs.value(number).unwrap();
        let is_fired = value.kind() == Kind::Trigger;
        let value = if is_fired {
            format!("{times}")
        } else {
            format!("{value:?}")
        };
        Some((number, value))
    })
    .collect()
}

fn words<const N: usize>(script: &Script, at: u32) -> [u32; N] {
    std::array::from_fn(|nth| script.vm.read(at + 4 * nth as u32))
}

/// Puts all there is to know of the first six at an address: whether each has changed, and
/// then what each is, but for the text.
fn reads(at: u32) -> String {
    let changed: String = (0..7)
        .map(|nth| {
            let at = at + 4 * nth;
            format!("(i32.store (i32.const {at}) (call $changed (input {nth})))")
        })
        .collect();
    let at = at + 28;
    format!(
        "{changed} (f32.store (i32.const {at}) (call $number (input 0)))
         (i32.store (i32.const {}) (call $boolean (input 1)))
         (i32.store (i32.const {}) (call $color (input 2)))
         (i32.store (i32.const {}) (call $choice (input 3)))
         (i32.store (i32.const {}) (call $fired (input 5)))",
        at + 4,
        at + 8,
        at + 12,
        at + 16,
    )
}

#[test]
fn a_script_reads_what_the_app_sets() {
    let _player = player();
    let mut inputs = inputs();
    // Before it starts: it is there in `init`, but for what is fired.
    inputs.set(3, InputValue::Choice(9)).unwrap();
    inputs.set(TRIGGER, InputValue::Trigger(2)).unwrap();
    let wasm = wasm(REALLOC, &reads(1024), &reads(2048));
    let mut script = load_with(&wasm, inputs).unwrap();
    let one = 1.5_f32.to_bits();
    let none = [0; 7];
    assert_eq!(words(&script, 1024), none);
    assert_eq!(words(&script, 1052), [one, 1, 0x1122_3344, 9, 0]);

    next(&mut script).unwrap();
    assert_eq!(words(&script, 2048), [0, 0, 0, 0, 0, 1, 0]);
    assert_eq!(words(&script, 2076), [one, 1, 0x1122_3344, 9, 2]);
    next(&mut script).unwrap();
    assert_eq!(words(&script, 2048), none);
    assert_eq!(words(&script, 2076), [one, 1, 0x1122_3344, 9, 0]);

    set(&mut script, 0, InputValue::Number(-2.0));
    set(&mut script, 1, InputValue::Boolean(false));
    // As it was: that is no change.
    set(&mut script, 2, InputValue::Color(0x1122_3344));
    set(&mut script, TEXT, InputValue::Text("é"));
    set(&mut script, NUMBERS, InputValue::Numbers(&[1.0, 2.0]));
    set(&mut script, TRIGGER, InputValue::Trigger(1));
    set(&mut script, TRIGGER, InputValue::Trigger(3));
    next(&mut script).unwrap();
    assert_eq!(words(&script, 2048), [1, 1, 0, 0, 0, 1, 0]);
    let two = (-2.0_f32).to_bits();
    assert_eq!(words(&script, 2076), [two, 0, 0x1122_3344, 9, 4]);
    // What is new now is elsewhere, and all that was new no longer is.
    set(&mut script, NUMBERS, InputValue::Numbers(&[]));
    next(&mut script).unwrap();
    assert_eq!(words(&script, 2048), [0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(words(&script, 2076), [two, 0, 0x1122_3344, 9, 0]);
    // The app hears nothing of what it did itself.
    assert_eq!(heard(&mut script), []);
}

#[test]
fn an_app_hears_what_the_script_sets() {
    let _player = player();
    let sets = "(call $fire (input 5)) (call $fire (input 5))
        (call $set-numbers (input 6) (i32.const 64) (i32.const 3))
        (call $set-text (input 4) (i32.const 80) (i32.const 3))
        (call $set-number (input 0) (f32.const 3)) (call $set-number (input 0) (f32.const 4))
        (call $set-boolean (input 1) (i32.const 0))
        (call $set-color (input 2) (i32.const 0x1122_3344))
        (call $set-choice (input 3) (i32.const 8))";
    let more = format!(
        r#"{REALLOC} (data (i32.const 64) "\00\00\80\3f\00\00\00\40\00\00\40\40") (data (i32.const 80) "aé")"#
    );
    let wasm = wasm(&more, sets, &format!("{sets} {}", reads(1024)));
    let mut script = load_with(&wasm, inputs()).unwrap();
    // Those with a value come first, and the colour was that already.
    let all = |times: &str| {
        [
            (0, "Number(4.0)"),
            (1, "Boolean(false)"),
            (3, "Choice(8)"),
            (4, "Text(\"aé\")"),
            (6, "Numbers([1.0, 2.0, 3.0])"),
            (5, times),
        ]
        .map(|(number, value)| (number, value.to_owned()))
    };
    // It did so in `init`.
    assert_eq!(heard(&mut script), all("2"));
    assert_eq!(heard(&mut script), []);

    next(&mut script).unwrap();
    // It was set to another and back, which is not looked into. What it was all along is
    // no news.
    let again = [(0, "Number(4.0)"), (TRIGGER, "2")];
    assert_eq!(
        heard(&mut script),
        again.map(|(nth, of)| (nth, of.to_owned()))
    );
    // It is not told of what it did itself, though it reads it.
    assert_eq!(words(&script, 1024), [0; 7]);
    let four = 4.0_f32.to_bits();
    assert_eq!(words(&script, 1052), [four, 0, 0x1122_3344, 8, 0]);

    // An app that does not ask hears it all at once, and only of what it is by then.
    set(&mut script, 0, InputValue::Number(0.0));
    set(&mut script, 3, InputValue::Choice(0));
    next(&mut script).unwrap();
    next(&mut script).unwrap();
    set(&mut script, 3, InputValue::Choice(1));
    let expected = [(0, "Number(4.0)"), (TRIGGER, "4")];
    assert_eq!(
        heard(&mut script),
        expected.map(|(nth, of)| (nth, of.to_owned()))
    );
}

/// Reads the text and the numbers to 1024 and 1032.
const COPIES: &str = "(call $text (input 4) (i32.const 1024))
    (call $numbers (input 6) (i32.const 1032))";

/// What of its memory is at a place that it was told, and whether nothing after that was
/// written.
fn copied(script: &Script, at: u32) -> (Vec<u8>, bool) {
    let [from, count] = words(script, at);
    let len = if at == 1024 { count } else { 4 * count };
    let bytes = |from: u32, len: u32| -> Vec<u8> {
        let word = |at: u32| script.vm.read(at & !3).to_le_bytes()[at as usize & 3];
        (from..from + len).map(word).collect()
    };

    (bytes(from, len), bytes(from + len, 16) == [0xEE; 16])
}

fn bytes(numbers: &[f32]) -> Vec<u8> {
    numbers.iter().flat_map(|of| of.to_le_bytes()).collect()
}

#[test]
fn a_script_is_given_texts_and_numbers() {
    let _player = player();
    let mut script = load(COPIES, COPIES);
    assert_eq!(copied(&script, 1024), ("é".into(), true));
    assert_eq!(copied(&script, 1032), (bytes(&[1.0, 2.0]), true));
    // More than there is of the tape, one that is no whole number of words, and none.
    let many: Vec<f32> = (0..100_000).map(|nth| nth as f32).collect();
    for (text, numbers) in [("löng", &many[..]), ("", &[]), ("a", &[0.5])] {
        set(&mut script, TEXT, InputValue::Text(text));
        set(&mut script, NUMBERS, InputValue::Numbers(numbers));
        next(&mut script).unwrap();
        assert_eq!(copied(&script, 1024), (text.into(), true));
        assert_eq!(copied(&script, 1032), (bytes(numbers), true));
    }
}

/// What it reads after it was set in the same `update` is what it set, with room for that.
#[test]
fn a_script_reads_back_what_it_sets() {
    let _player = player();
    // Of numbers fewer, more, and more than the tape has room for; text likewise.
    for (numbers, text) in [(1, 0), (50, 5), (70_000, 70_001)] {
        let update = format!(
            "(memory.fill (i32.const 200000) (i32.const 0x3F) (i32.const 300000))
             (call $set-numbers (input 6) (i32.const 200000) (i32.const {numbers}))
             (call $set-text (input 4) (i32.const 200000) (i32.const {text}))
             (global.set $top (i32.const 600000)) {COPIES}"
        );
        let mut script = load("", &update);
        // Another before it and after, so that the table is told of in between.
        set(&mut script, 3, InputValue::Choice(1));
        for _ in 0..2 {
            next(&mut script).unwrap();
            let all = vec![0x3F; 4 * numbers as usize];
            assert_eq!(copied(&script, 1032), (all, true), "{numbers}");
            let all = vec![0x3F; text as usize];
            assert_eq!(copied(&script, 1024), (all, true), "{text}");
            set(&mut script, 3, InputValue::Choice(2));
            set(&mut script, 7, InputValue::Text("other"));
        }
        let InputValue::Numbers(of_app) = script.inputs().unwrap().value(NUMBERS).unwrap() else {
            panic!("no numbers");
        };
        assert_eq!(of_app.len(), numbers as usize);
    }
}

#[test]
fn an_input_is_found_by_its_id_and_kind() {
    let _player = player();
    let kinds = [
        "number", "boolean", "color", "choice", "text", "trigger", "numbers",
    ];
    // It is what the `.wit` has it be.
    let mut resolve = wit_parser::Resolve::default();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/wit");
    resolve.push_dir(path).unwrap();
    let kind = |of: &wit_parser::TypeDef| {
        let is_of_inputs = matches!(of.owner, wit_parser::TypeOwner::Interface(id)
            if resolve.interfaces[id].name.as_deref() == Some("inputs"));
        match &of.kind {
            wit_parser::TypeDefKind::Enum(kinds) if is_of_inputs => Some(kinds.cases.clone()),
            _ => None,
        }
    };
    let listed = resolve.types.iter().find_map(|(_, of)| kind(of)).unwrap();
    assert!(listed.iter().map(|case| &*case.name).eq(kinds));

    let find = |name: &str, kind: usize| {
        let more = format!(r#"{REALLOC} (data (i32.const 64) "{name}")"#);
        let len = name.len();
        let init = format!(
            "(call $find (i32.const 64) (i32.const {len}) (i32.const {kind}) (i32.const 1024))"
        );
        let script = load_with(&wasm(&more, &init, ""), inputs())?;
        Ok::<[u32; 2], ScriptError>(words(&script, 1024))
    };
    for (nth, name) in kinds.iter().enumerate() {
        assert_eq!(find(name, nth), Ok([1, id(nth as u32)]), "{name}");
        assert_eq!(find(name, (nth + 1) % 7), Ok([0, 0]), "{name}");
    }
    assert_eq!(find("numbe", 0), Ok([0, 0]));
    assert_eq!(find("", 0), Ok([0, 0]));
    assert_eq!(find("number", 7), Ok([0, 0]));
    assert!(matches!(
        find(&"a".repeat(1025), 0),
        Err(ScriptError::Refused(_))
    ));

    // One that is loaded without any finds none, and is not stopped.
    let more = format!(r#"{REALLOC} (data (i32.const 64) "number")"#);
    let init = "(call $find (i32.const 64) (i32.const 6) (i32.const 0) (i32.const 1024))";
    let wasm = wasm(&more, init, &reads(2048));
    let mut script = Script::load(&wasm, [1.0; 2], Assets::default()).unwrap();
    assert_eq!(words(&script, 1024), [0, 0]);
    next(&mut script).unwrap();
}

#[test]
fn a_script_that_sets_what_is_wrong_is_stopped() {
    let _player = player();
    let is_refused = |update: &str| {
        let more = format!(r#"{REALLOC} (data (i32.const 64) "\ff\ff\ff\ff\00\00\c0\7f")"#);
        let mut script = load_with(&wasm(&more, "", update), inputs()).unwrap();
        let ran = next(&mut script);
        assert!(
            matches!(ran, Err(ScriptError::Refused(_))),
            "{update}: {ran:?}"
        );
    };
    for update in [
        // Another kind, and one there is not.
        "(call $set-number (input 4) (f32.const 1))",
        "(call $set-number (input 5) (f32.const 1))",
        "(call $set-number (i32.const 0) (f32.const 1))",
        "(call $set-number (i32.const 264) (f32.const 1))",
        "(call $set-number (i32.const -1) (f32.const 1))",
        "(call $set-number (i32.const 257) (f32.const 1))",
        "(call $set-boolean (input 0) (i32.const 1))",
        "(call $set-choice (input 2) (i32.const 1))",
        "(call $set-text (input 6) (i32.const 0) (i32.const 1))",
        "(call $set-numbers (input 4) (i32.const 0) (i32.const 1))",
        "(call $fire (input 0))",
        "(call $text (input 6) (i32.const 1024))",
        "(call $numbers (i32.const 6) (i32.const 1024))",
        // To read one is no better, though the player is not asked for that.
        "(drop (call $number (input 1)))",
        "(drop (call $number (i32.const 0)))",
        "(drop (call $number (i32.const 512)))",
        "(drop (call $boolean (input 0)))",
        "(drop (call $color (input 3)))",
        "(drop (call $choice (input 2)))",
        "(drop (call $fired (input 0)))",
        "(drop (call $changed (i32.const 0)))",
        "(drop (call $changed (i32.const 2048)))",
        "(drop (call $changed (i32.const -1)))",
        // What is no number and what is no text.
        "(call $set-number (input 0) (f32.const nan))",
        "(call $set-number (input 0) (f32.const inf))",
        "(call $set-numbers (input 6) (i32.const 68) (i32.const 1))",
        "(call $set-text (input 4) (i32.const 64) (i32.const 1))",
    ] {
        is_refused(update);
    }

    // As much as it has of memory, in one and in many.
    let mut script = load(
        "",
        "(call $set-text (input 4) (i32.const 1048576) (i32.const 1000000))
         (call $set-text (input 7) (i32.const 1048576) (i32.const 1000000))
         (call $set-text (input 4) (i32.const 1048576) (i32.const 1))",
    );
    for _ in 0..20 {
        next(&mut script).unwrap();
    }
}

#[test]
fn texts_and_numbers_have_a_limit_together() {
    let mut inputs = inputs();
    let long = "a".repeat(9 << 20);
    inputs.set(TEXT, InputValue::Text(&long)).unwrap();
    assert!(inputs
        .set_by_script(id(7), InputValue::Text(&long))
        .is_err());
    assert!(inputs.set(7, InputValue::Text(&long)).is_err());
    assert_eq!(inputs.value(7), Some(InputValue::Text("")));
    // In place of the first there is room.
    inputs.set(TEXT, InputValue::Text(&long[1..])).unwrap();
    inputs.set(TEXT, InputValue::Text("")).unwrap();
    inputs
        .set_by_script(id(7), InputValue::Text(&long))
        .unwrap();
}

/// What was let go of is not kept without counting.
#[test]
fn texts_and_numbers_keep_no_more_memory_than_they_need() {
    let mut inputs = Inputs::default();
    let ids: Vec<_> = (0..40)
        .map(|nth| std::ffi::CString::new(format!("{nth}")).unwrap())
        .collect();
    for (nth, id) in ids.iter().enumerate() {
        let [text, numbers] = [InputValue::Text(""), InputValue::Numbers(&[])];
        assert!(inputs.add(id, if nth % 2 == 0 { text } else { numbers }, false));
    }
    let (text, numbers) = ("a".repeat(8 << 20), vec![1.0; 2 << 20]);
    let [text_id, numbers_id] = [Kind::Text, Kind::Numbers].map(Kind::tag);
    for nth in (0..40).step_by(2) {
        for len in [text.len(), 1, 0] {
            inputs
                .set_by_script(text_id | nth, InputValue::Text(&text[..len]))
                .unwrap();
        }
        for len in [numbers.len(), 1, 0] {
            let numbers = InputValue::Numbers(&numbers[..len]);
            inputs
                .set_by_script(numbers_id | (nth + 1), numbers)
                .unwrap();
        }
    }
    assert!(inputs.room() <= 40 << 10, "{}", inputs.room());
    // One that grows bit by bit has some to spare, and not more than that.
    for len in (0..text.len()).step_by(100_003) {
        inputs
            .set_by_script(text_id, InputValue::Text(&text[..len]))
            .unwrap();
        assert!(
            inputs.room() <= 2 * len + (40 << 10),
            "{} for {len}",
            inputs.room()
        );
    }
}

/// Where a script says there is room is where the player writes, if that is its own.
#[test]
fn a_script_has_to_make_room() {
    let _player = player();
    let run = |realloc: &str| {
        let mut script = load_with(&wasm(realloc, "", COPIES), inputs())?;
        next(&mut script)
    };
    let realloc = |answer: &str| {
        format!(r#"(func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) {answer})"#)
    };
    assert_eq!(run(&realloc("(i32.const 4096)")), Ok(()));
    let missing = ScriptError::MissingExport("cabi_realloc");
    assert_eq!(run(""), Err(missing.clone()));
    assert_eq!(
        run(r#"(global (export "cabi_realloc") i32 (i32.const 0))"#),
        Err(missing)
    );
    let other = r#"(func (export "cabi_realloc") (param i32) (result i32) (i32.const 0))"#;
    assert!(matches!(run(other), Err(ScriptError::Unsupported(_))));

    let end = 40 << 16;
    for at in [end - 1, end, -1, -(super::mailbox::SIZE as i32), i32::MIN] {
        let ran = run(&realloc(&format!("(i32.const {at})")));
        assert!(matches!(ran, Err(ScriptError::Refused(_))), "{at}: {ran:?}");
    }
    let ran = run(&realloc("(unreachable)"));
    assert!(matches!(ran, Err(ScriptError::Trap(_))), "{ran:?}");
    // Nor is the place for the answer out of its memory.
    for at in [end - 7, -4] {
        let update = format!("(call $text (input 4) (i32.const {at}))");
        let mut script = load("", &update);
        let ran = next(&mut script);
        assert!(matches!(ran, Err(ScriptError::Trap(_))), "{at}: {ran:?}");
    }
}

/// A job reads what there is, and sets nothing: who was last would be left to chance.
#[test]
fn a_job_reads_inputs_and_sets_none() {
    let _player = player();
    let run = |job: &str| {
        let more = format!(
            r#"{REALLOC} (func (export "dotlottie:script/work@0.1.0#job") (param $n i32) {job})
            (global (export "__stack_pointer") (mut i32) (i32.const 50000))"#
        );
        let update = format!("(call $run (i32.const 40)) {COPIES}");
        let wasm = parse(format!(
            r#"(module (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
            {} (memory (export "memory") 40 40) {more}
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) {update}))"#,
            imports()
        ));
        let mut script = load_with(&wasm, inputs()).unwrap();
        for number in [2.0, 3.0] {
            set(&mut script, NUMBER, InputValue::Number(number));
            next(&mut script)?;
        }
        Ok::<_, ScriptError>(script)
    };
    let script = run("(f32.store (i32.add (i32.const 2048)
        (i32.mul (local.get $n) (i32.const 4))) (call $number (input 0)))");
    let script = script.unwrap();
    assert_eq!(words(&script, 2048), [3.0_f32.to_bits(); 40]);
    // Its memory is one that threads share, where there are any.
    assert_eq!(copied(&script, 1032), (bytes(&[1.0, 2.0]), true));

    for job in [
        "(call $set-number (input 0) (f32.const 1))",
        "(call $set-text (input 4) (i32.const 0) (i32.const 1))",
        "(call $fire (input 5))",
        "(call $text (input 4) (i32.const 1024))",
    ] {
        assert!(run(job).is_err(), "{job}");
    }
}

/// In a .lottie, by the player.
#[cfg(feature = "dotlottie")]
mod of_a_file {
    use super::*;
    use crate::dotlottie::build_zip;

    const LISTED: &str = r##"[
        {"id":"number","type":"number","value":5}, {"id":"wrong","type":"none"},
        {"id":"boolean","type":"boolean"}, {"id":"color","type":"color","value":"#11223344"},
        {"id":"choice","type":"choice","options":[{"value":2}]}, {"id":"text","type":"text"},
        {"id":"trigger","type":"trigger"}, {"id":"numbers","type":"numbers","value":[1]},
        {"id":"score","type":"number","value":10,"readonly":true}]"##;
    const SCORE: u32 = Kind::Number.tag() | 7;

    /// `game` adds the number to the score, and fires if it was fired. `other` has only a
    /// text that is called `number`.
    fn file(starts: &str) -> Vec<u8> {
        let manifest = format!(
            r#"{{"version":"2","animations":[],"initial":{{{starts}}},"scripts":[
                {{"id":"game","width":8,"height":8,"inputs":{LISTED}}},
                {{"id":"other","width":8,"height":8,"inputs":[{{"id":"number","type":"text"}}]}},
                {{"id":"broken","width":8,"height":8,"inputs":{LISTED}}}]}}"#
        );
        let adds = format!(
            "(call $set-number (i32.const {SCORE})
                (f32.add (call $number (i32.const {SCORE})) (call $number (input 0))))"
        );
        let update = format!("{adds} (if (call $fired (input 5)) (then (call $fire (input 5))))");
        let game = wasm(REALLOC, &adds, &update);
        build_zip(&[
            ("manifest.json", manifest.as_bytes(), true),
            ("w/game.wasm", &game, true),
            ("w/broken.wasm", b"none", true),
            ("w/other.wasm", &wasm(REALLOC, "", ""), true),
        ])
    }

    const STARTS: &str = r#""script":"game""#;

    fn number(player: &Player, id: &CStr) -> f32 {
        match player.script_input(id) {
            Some(InputValue::Number(number)) => number,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_app_goes_by_the_ids() {
        let mut player = player();
        assert_eq!(player.script_input(c"number"), None);
        assert_eq!(player.poll_script_input(), None);
        player.load_dotlottie_data(&file(STARTS)).unwrap();
        assert_eq!(player.script_error(), None);
        // What it did in `init` is heard before the first frame.
        let score = Some((c"score", InputValue::Number(15.0)));
        assert_eq!(player.poll_script_input(), score);
        assert_eq!(player.poll_script_input(), None);
        assert_eq!(player.script_input(c"choice"), Some(InputValue::Choice(2)));

        player
            .set_script_input(c"number", InputValue::Number(1.0))
            .unwrap();
        player
            .set_script_input(c"trigger", InputValue::Trigger(2))
            .unwrap();
        assert_eq!(number(&player, c"number"), 1.0);
        player.tick(16.0).unwrap();
        let score = Some((c"score", InputValue::Number(16.0)));
        assert_eq!(player.poll_script_input(), score);
        let fired = Some((c"trigger", InputValue::Trigger(1)));
        assert_eq!(player.poll_script_input(), fired);
        assert_eq!(player.poll_script_input(), None);

        let index = player.script_input_index(c"number").unwrap();
        player
            .set_script_input_at(index, InputValue::Number(2.0))
            .unwrap();
        assert_eq!(player.script_input_at(index), Some(InputValue::Number(2.0)));

        for (id, value) in [
            (c"none", InputValue::Number(1.0)),
            (c"wrong", InputValue::Number(1.0)),
            (c"number", InputValue::Boolean(true)),
            (c"number", InputValue::Number(f32::NAN)),
            (c"numbers", InputValue::Numbers(&[1.0, f32::INFINITY])),
            // That is for the script.
            (c"score", InputValue::Number(1.0)),
        ] {
            assert!(
                player.set_script_input(id, value).is_err(),
                "{id:?} {value:?}"
            );
        }
        assert!(player
            .set_script_input_at(99, InputValue::Number(1.0))
            .is_err());
        assert_eq!(number(&player, c"score"), 16.0);

        player.unload_script();
        assert_eq!(player.script_input(c"number"), None);
        assert_eq!(player.script_input_index(c"number"), None);
    }

    /// A game goes on from where it was, whether it starts with the file or later.
    #[test]
    fn what_is_set_before_a_script_starts_is_there_in_its_init() {
        for starts in [STARTS, ""] {
            let mut player = player();
            let set = |player: &mut Player, id, value| player.set_script_input(id, value).unwrap();
            if starts.is_empty() {
                player.load_dotlottie_data(&file(starts)).unwrap();
            }
            set(&mut player, c"score", InputValue::Number(1.0));
            set(&mut player, c"score", InputValue::Number(100.0));
            set(&mut player, c"number", InputValue::Number(3.0));
            set(&mut player, c"none", InputValue::Number(3.0));
            set(&mut player, c"text", InputValue::Boolean(true));
            set(&mut player, c"trigger", InputValue::Trigger(1));
            assert!(player
                .set_script_input(c"number", InputValue::Number(f32::NAN))
                .is_err());
            if starts.is_empty() {
                player.load_script(c"game").unwrap();
            } else {
                player.load_dotlottie_data(&file(starts)).unwrap();
            }
            assert_eq!(number(&player, c"score"), 103.0);
            assert_eq!(player.script_input(c"text"), Some(InputValue::Text("")));
            player.tick(16.0).unwrap();
            assert_eq!(number(&player, c"score"), 106.0);
            player.poll_script_input();
            let fired = Some((c"trigger", InputValue::Trigger(1)));
            assert_eq!(player.poll_script_input(), fired);

            // One that does not start leaves what is kept to the next, that does.
            player.unload_script();
            set(&mut player, c"score", InputValue::Number(50.0));
            assert!(player.load_script_data(b"none", 8.0, 8.0).is_err());
            assert!(player.load_script(c"broken").is_err());
            player.load_script(c"game").unwrap();
            assert_eq!(number(&player, c"score"), 55.0);

            // That was for the one script, and it has it no more.
            player.load_script(c"game").unwrap();
            assert_eq!(number(&player, c"score"), 15.0);
        }
    }

    #[test]
    fn a_script_has_the_inputs_of_its_own_entry() {
        let mut player = player();
        player.load_dotlottie_data(&file(STARTS)).unwrap();
        player.load_script(c"other").unwrap();
        assert_eq!(player.script_input(c"number"), Some(InputValue::Text("")));
        assert_eq!(player.script_input(c"score"), None);
        // One from bytes has none that are listed.
        player
            .load_script_data(&wasm(REALLOC, "", ""), 8.0, 8.0)
            .unwrap();
        assert_eq!(player.script_input(c"number"), None);

        // Without a canvas none starts, so it is kept.
        let mut player = Player::new();
        player
            .set_script_input(c"score", InputValue::Number(1.0))
            .unwrap();
        player.load_dotlottie_data(&file(STARTS)).unwrap();
        assert_eq!(player.script_error(), Some(&ScriptError::NoTarget));
        player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
        player.load_script(c"game").unwrap();
        assert_eq!(number(&player, c"score"), 6.0);
    }
}
