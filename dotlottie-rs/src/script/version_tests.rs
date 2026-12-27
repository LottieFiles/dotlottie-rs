use std::collections::BTreeSet;
use std::fmt::Write;

use wit_parser::{Resolve, Type, TypeDef, TypeDefKind, TypeId, TypeOwner, WorldItem};

use super::contract::{self, Named, CASES};
use super::draw_tests::script as calls;
use super::{Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

const AT: u32 = 1024;

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
    player
}

fn load(wasm: &[u8]) -> Result<Script, ScriptError> {
    Script::load(wasm, [1.0; 2], Assets::default())
}

fn script(version: &str, more: &str, update: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {more} (memory (export "memory") 5 20)
        (global (export "__stack_pointer") (mut i32) (i32.const 50000))
        (func (export "dotlottie:script/lifecycle{version}#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle{version}#update") (param f32) {update}))"#
    ))
    .unwrap()
}

#[test]
fn only_another_major_version_is_refused() {
    let _player = player();
    let root = |version: &str| {
        let module = format!("dotlottie:script/scene{version}");
        let import = format!(r#"(import "{module}" "root" (func $root (result i32)))"#);
        (module, import)
    };
    let update = format!("(i32.store (i32.const {AT}) (i32.add (call $root) (i32.const 1)))");
    for version in [
        "@0.1.0",
        "@0.0.9",
        "@0.1.9",
        "@0.2.0",
        "@0.30.1",
        "@0.2.0-rc.1",
    ] {
        for exported in ["@0.1.0", version] {
            let (_, import) = root(version);
            let mut script = load(&script(exported, &import, &update)).unwrap();
            script.update(0.0).unwrap();
            assert_ne!(script.vm.read(AT), 0, "{version}");
        }
    }
    for version in ["@1.0.0", "@1.1.0", "@2.0.0", "@10.0.0", "@01.0.0", "@", ""] {
        let (module, import) = root(version);
        assert_eq!(
            load(&script("@0.1.0", &import, "")).err(),
            Some(ScriptError::OtherVersion(module)),
            "{version}"
        );
        let ran = load(&script(version, "", "")).err();
        assert!(
            matches!(&ran, Some(ScriptError::OtherVersion(name)) if name.contains("lifecycle")),
            "{version}: {ran:?}"
        );
    }
}

#[test]
fn a_function_there_is_not_stops_only_a_script_that_calls_it() {
    let _player = player();
    const LATER: &str = r#"
        (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
        (import "dotlottie:script/scene@0.2.0" "[method]node.glow"
            (func $glow (param i32 f32) (result f32)))
        (import "dotlottie:script/later@0.9.1" "all"
            (func $all (param i64 f64 v128 funcref) (result i32 i64)))
        (import "dotlottie:script/later@0.9.1" "none" (func $none))
        (global $frame (mut i32) (i32.const 0))"#;
    let glow = "(drop (call $glow (call $root) (f32.const 1)))";
    let all = "(call $all (i64.const 1) (f64.const 1) (v128.const i64x2 1 1) (ref.null func))
        (drop) (drop)";
    let run = |more: &str, call: &str| {
        let update = format!(
            "(if (global.get $frame) (then {call}))
             (global.set $frame (i32.const 1))
             (i32.store (i32.const {AT}) (i32.add (i32.load (i32.const {AT})) (i32.const 1)))"
        );
        let mut script = load(&script("@0.2.0", &format!("{LATER} {more}"), &update)).unwrap();
        script.update(0.0).unwrap();
        assert_eq!(script.vm.read(AT), 1);
        let ran = script.update(0.0);
        assert_eq!(script.vm.read(AT), 1 + u32::from(ran.is_ok()), "{call}");
        ran
    };
    for (call, name) in [
        (glow, "scene@0.2.0#[method]node.glow"),
        (all, "later@0.9.1#all"),
        ("(call $none)", "later@0.9.1#none"),
    ] {
        let name = format!("dotlottie:script/{name}");
        assert_eq!(run("", call), Err(ScriptError::UnknownFunction(name)));
    }
    assert!(run("", "").is_ok());
    let own = format!("(func $own {glow})");
    let ran = run(&own, "(call $own)");
    assert!(
        matches!(ran, Err(ScriptError::UnknownFunction(_))),
        "{ran:?}"
    );
    let init = wat::parse_str(format!(
        r#"(module {LATER} (memory (export "memory") 1)
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) (call $none))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#
    ));
    let ran = load(&init.unwrap()).err();
    assert!(matches!(&ran, Some(ScriptError::UnknownFunction(name)) if name.contains("none")));

    for (module, name) in [
        ("env", "f"),
        ("wasi_snapshot_preview1", "fd_write"),
        ("dotlottie:other/scene@0.1.0", "root"),
        ("dotlottie", "flush"),
    ] {
        let import = format!(r#"(import "{module}" "{name}" (func))"#);
        assert_eq!(
            load(&script("@0.1.0", &import, "")).err(),
            Some(ScriptError::UnknownImport(format!("{module}#{name}")))
        );
    }
    let import = r#"(import "dotlottie:script/later@0.2.0" "f" (global i32))"#;
    assert!(load(&script("@0.1.0", import, "")).is_err());
}

#[test]
fn a_script_of_a_later_contract_runs_if_it_asks_first() {
    let _player = player();
    const MORE: &str = r#"
        (import "dotlottie:script/system@0.1.0" "has" (func $has (param i32 i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
        (import "dotlottie:script/effects@0.1.0" "blur" (func $blur (param i32 f32)))
        (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
        (import "dotlottie:script/workers@0.1.0" "[constructor]worker" (func $hire (result i32)))
        (import "dotlottie:script/workers@0.1.0" "[resource-drop]worker" (func $fire (param i32)))
        (import "dotlottie:script/gpu@0.1.0" "[static]shader.load"
            (func $load (param i32 i32 i32)))
        (func (export "dotlottie:script/work@0.1.0#job") (param i32) unreachable)
        (func (export "dotlottie:script/inbox@0.1.0#message") (param i32 i32) unreachable)
        (data (i32.const 2048) "effects.blur")
        (data (i32.const 2064) "jobs.run")
        (data (i32.const 2080) "workers.worker")
        (data (i32.const 2096) "gpu.shader.load")"#;
    for (at, len, call, name) in [
        (
            2048,
            12,
            "(call $blur (call $root) (f32.const 1))",
            "effects@0.1.0#blur",
        ),
        (2064, 8, "(call $run (i32.const 9))", "jobs@0.1.0#run"),
        (
            2080,
            14,
            "(call $fire (call $hire))",
            "workers@0.1.0#[constructor]worker",
        ),
        (
            2096,
            15,
            "(call $load (i32.const 0) (i32.const 0) (i32.const 512))",
            "gpu@0.1.0#[static]shader.load",
        ),
    ] {
        let update = format!(
            "(if (call $has (i32.const {at}) (i32.const {len})) (then {call}))
            (i32.store (i32.const {AT}) (i32.const 1))"
        );
        let mut asks = load(&script("@0.1.0", MORE, &update)).unwrap();
        asks.update(0.0).unwrap();
        assert_eq!(asks.vm.read(AT), 1, "{name}");
        let mut calls = load(&script("@0.1.0", MORE, call)).unwrap();
        let name = format!("dotlottie:script/{name}");
        assert_eq!(calls.update(0.0), Err(ScriptError::UnknownFunction(name)));
    }
}

#[test]
fn a_script_asks_what_there_is() {
    let _player = player();
    let has = |name: &[u8]| {
        let bytes: String = name.iter().map(|byte| format!("\\{byte:02x}")).collect();
        let more = format!(
            r#"(import "dotlottie:script/system@0.1.0" "has"
                (func $has (param i32 i32) (result i32)))
            (data (i32.const 2048) "{bytes}")"#
        );
        let len = name.len();
        let update = format!(
            "(i32.store (i32.const {AT}) (i32.add (i32.const 5)
                (call $has (i32.const 2048) (i32.const {len}))))"
        );
        let mut script = load(&script("@0.1.0", &more, &update))?;
        script.update(0.0)?;
        Ok::<_, ScriptError>(script.vm.read(AT) - 5)
    };
    for name in [
        "text.measure",
        "scene.root",
        "scene.node",
        "scene.node.set-clip",
        "audio.sound.load",
        "audio.playback.position",
        "scene.blend.add",
        "scene.blend.color-dodge",
        "inputs.kind.numbers",
        "system.has",
    ] {
        assert_eq!(has(name.as_bytes()), Ok(1), "{name}");
    }
    for name in [
        "",
        ".",
        "scene",
        "scene.",
        ".root",
        "root",
        "scene.set-clip",
        "scene.node.glow",
        "scene.[method]node.set-clip",
        "scene.blend",
        "scene.blend.",
        "scene.blend.glow",
        "scene.mask.multiply",
        "text.root",
        "text.measure ",
        "Text.Measure",
        "later.all",
        "effects.blur",
        "jobs.run",
        "dotlottie:script/scene@0.1.0.root",
    ] {
        assert_eq!(has(name.as_bytes()), Ok(0), "{name}");
    }
    assert_eq!(has(b"scene.\xFF"), Ok(0));
    assert_eq!(has(&[b'a'; 1024]), Ok(0));
}

fn wit() -> (Resolve, Vec<(wit_parser::InterfaceId, bool)>) {
    let mut resolve = Resolve::default();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/wit");
    resolve.push_dir(path).unwrap();
    let mut interfaces = BTreeSet::new();
    for (_, world) in &resolve.worlds {
        for (items, is_exported) in [(&world.imports, false), (&world.exports, true)] {
            interfaces.extend(items.values().filter_map(|item| match item {
                WorldItem::Interface { id, .. } => Some((*id, is_exported)),
                _ => None,
            }));
        }
    }
    let interfaces = interfaces.into_iter().collect();

    (resolve, interfaces)
}

fn owned(resolve: &Resolve, of: &TypeDef) -> Option<(String, String)> {
    let TypeOwner::Interface(id) = of.owner else {
        return None;
    };

    Some((resolve.interfaces[id].name.clone()?, of.name.clone()?))
}

#[test]
fn the_cases_are_those_of_the_wit() {
    let (resolve, _) = wit();
    let mut listed = Vec::new();
    for (_, of) in &resolve.types {
        if let TypeDefKind::Enum(cases) = &of.kind {
            let (interface, name) = owned(&resolve, of).unwrap();
            let cases: Vec<_> = cases.cases.iter().map(|case| case.name.clone()).collect();
            listed.push((interface, name, cases));
        }
    }
    let mut ours: Vec<_> = CASES
        .iter()
        .map(|(interface, name, cases)| {
            let cases: Vec<_> = cases.iter().map(|case| (*case).to_owned()).collect();
            ((*interface).to_owned(), (*name).to_owned(), cases)
        })
        .collect();
    listed.sort();
    ours.sort();
    assert_eq!(ours, listed);

    let _player = player();
    let mut taken = 0;
    for (name, call) in [
        ("scene.kind", "k = node.new ?"),
        ("scene.blend", "node.set-blend n ?"),
        ("scene.mask", "c = node.new 1\n node.set-mask n 1 c ?"),
        ("shape.cap", "set-stroke-style n ? 0 4"),
        ("shape.join", "set-stroke-style n 0 ? 4"),
        ("shape.fill-rule", "set-fill-rule n ?"),
        ("text.wrap", "t = node.new 2\n text.set-box t 9 9 ?"),
    ] {
        let (interface, own) = name.split_once('.').unwrap();
        let (_, _, cases) = CASES
            .iter()
            .find(|(of, ty, _)| (*of, *ty) == (interface, own))
            .unwrap();
        let run = |case: usize| {
            let call = call.replace('?', &case.to_string());
            load(&calls(&[&call])).unwrap().update(0.0)
        };
        assert!(run(cases.len() - 1).is_ok(), "{name}");
        let ran = run(cases.len());
        assert!(
            matches!(ran, Err(ScriptError::Refused(_))),
            "{name}: {ran:?}"
        );
        taken += 1;
    }
    assert_eq!(taken + 2, CASES.len());
    assert_eq!(contract::find("env", "f"), Named::Foreign);
}

fn used(resolve: &Resolve, ty: &Type) -> String {
    let Type::Id(id) = ty else {
        return format!("{ty:?}").to_lowercase();
    };

    match owned(resolve, &resolve.types[*id]) {
        Some(_) => named(resolve, *id),
        None => kind(resolve, &resolve.types[*id].kind),
    }
}

fn named(resolve: &Resolve, id: TypeId) -> String {
    let of = &resolve.types[id];
    if let TypeDefKind::Type(Type::Id(other)) = of.kind {
        return named(resolve, other);
    }
    let (interface, name) = owned(resolve, of).unwrap();

    format!("{interface}.{name}")
}

fn kind(resolve: &Resolve, of: &TypeDefKind) -> String {
    let fields = |fields: &[wit_parser::Field]| {
        let all = fields.iter();
        let all = all.map(|field| format!("{}: {}", field.name, used(resolve, &field.ty)));
        all.collect::<Vec<_>>().join(", ")
    };

    match of {
        TypeDefKind::Type(ty) => used(resolve, ty),
        TypeDefKind::Record(record) => format!("record {{ {} }}", fields(&record.fields)),
        TypeDefKind::Resource => "resource".into(),
        TypeDefKind::Handle(wit_parser::Handle::Own(id)) => named(resolve, *id),
        TypeDefKind::Handle(wit_parser::Handle::Borrow(id)) => {
            format!("borrow<{}>", named(resolve, *id))
        }
        TypeDefKind::Option(ty) => format!("option<{}>", used(resolve, ty)),
        TypeDefKind::List(ty) => format!("list<{}>", used(resolve, ty)),
        TypeDefKind::Tuple(tuple) => {
            let all: Vec<_> = tuple.types.iter().map(|ty| used(resolve, ty)).collect();
            format!("tuple<{}>", all.join(", "))
        }
        other => panic!("say how a {} is written", other.as_str()),
    }
}

fn has_enum(resolve: &Resolve, ty: &Type) -> bool {
    let Type::Id(id) = ty else {
        return false;
    };

    match &resolve.types[*id].kind {
        TypeDefKind::Enum(_) => true,
        TypeDefKind::Type(ty) | TypeDefKind::Option(ty) | TypeDefKind::List(ty) => {
            has_enum(resolve, ty)
        }
        TypeDefKind::Record(record) => {
            let mut fields = record.fields.iter();
            fields.any(|field| has_enum(resolve, &field.ty))
        }
        TypeDefKind::Tuple(tuple) => tuple.types.iter().any(|ty| has_enum(resolve, ty)),
        _ => false,
    }
}

fn lines() -> BTreeSet<String> {
    let (resolve, interfaces) = wit();
    let mut lines = BTreeSet::new();
    for (id, is_exported) in interfaces {
        let interface = &resolve.interfaces[id];
        let own = interface.name.as_deref().unwrap();
        for function in interface.functions.values() {
            let mut line = format!("{own}.{}(", function.name);
            for (nth, param) in function.params.iter().enumerate() {
                let between = if nth == 0 { "" } else { ", " };
                let ty = used(&resolve, &param.ty);
                write!(line, "{between}{}: {ty}", param.name).unwrap();
            }
            line.push(')');
            if let Some(result) = &function.result {
                write!(line, " -> {}", used(&resolve, result)).unwrap();
                assert!(!has_enum(&resolve, result), "{line}: see `contract.rs`");
            }
            lines.insert(if is_exported {
                format!("{line}, which the script exports")
            } else {
                line
            });
        }
        for (name, id) in &interface.types {
            let numbered = |names: Vec<&String>| {
                let all = names.into_iter().enumerate();
                all.map(|(nth, case)| format!("{own}.{name}.{case} = {nth}"))
                    .collect::<Vec<_>>()
            };
            match &resolve.types[*id].kind {
                TypeDefKind::Type(Type::Id(_)) => {}
                TypeDefKind::Enum(of) => {
                    lines.extend(numbered(of.cases.iter().map(|case| &case.name).collect()));
                }
                TypeDefKind::Flags(of) => {
                    assert!(of.flags.len() <= 8, "{own}.{name}");
                    lines.extend(numbered(of.flags.iter().map(|flag| &flag.name).collect()));
                }
                of => {
                    lines.insert(format!("{own}.{name}: {}", kind(&resolve, of)));
                }
            }
        }
    }

    lines
}

#[test]
fn what_scripts_were_built_against_stays() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/script/contract.txt");
    let saved = std::fs::read_to_string(path).unwrap_or_default();
    let saved: BTreeSet<_> = saved.lines().map(str::to_owned).collect();
    let is = lines();
    let gone: Vec<_> = saved.difference(&is).collect();
    assert!(gone.is_empty(), "this breaks scripts there are: {gone:#?}");

    if std::env::var_os("SAVE_CONTRACT").is_some() {
        let all: String = is.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(path, all).unwrap();
        return;
    }
    let new: Vec<_> = is.difference(&saved).collect();
    assert!(
        new.is_empty(),
        "run this test with SAVE_CONTRACT=1 to save what is new: {new:#?}"
    );
}
