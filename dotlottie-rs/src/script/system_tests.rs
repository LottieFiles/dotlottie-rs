//! What a script logs, and what it is told of the time and the seed.

use super::{Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

const IMPORTS: &str = r#"
    (import "dotlottie:script/system@0.1.0" "log" (func $log (param i32 i32)))
    (import "dotlottie:script/system@0.1.0" "now" (func $now (param i32)))
    (import "dotlottie:script/system@0.1.0" "seed" (func $seed (result i32)))"#;
/// Where the time is asked for, with something before it and after it.
const TIME: u32 = 1024;
const SEED: u32 = 2048;

fn wasm(init: &str, update: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module {IMPORTS} (memory (export "memory") 1 1)
        (data (i32.const 0) "started") (data (i32.const 16) "né") (data (i32.const 32) "bad\ff")
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) {init})
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) {update}))"#
    ))
    .unwrap()
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(8, 8, ColorSpace::ABGR8888).unwrap();
    player
}

fn logged(player: &mut Player) -> Vec<String> {
    let lines = std::iter::from_fn(|| Some(player.poll_script_log()?.to_str().unwrap().to_owned()));
    lines.collect()
}

fn load(init: &str, update: &str) -> Script {
    Script::load(&wasm(init, update), [1.0; 2], Assets::default()).unwrap()
}

#[test]
fn an_app_reads_what_a_script_logs() {
    let mut player = player();
    let line = "(call $log (i32.const 16) (i32.const 3))";
    let started = "(call $log (i32.const 0) (i32.const 7))";
    player
        .load_script_data(&wasm(started, line), 8.0, 8.0)
        .unwrap();
    assert_eq!(logged(&mut player), ["started"]);
    for _ in 0..2 {
        player.tick(16.0).unwrap();
    }
    assert_eq!(logged(&mut player), ["né", "né"]);
    // Empty, and not of UTF-8: neither is a reason to stop it.
    let odd = "(call $log (i32.const 0) (i32.const 0)) (call $log (i32.const 32) (i32.const 4))";
    player.load_script_data(&wasm(odd, ""), 8.0, 8.0).unwrap();
    assert_eq!(logged(&mut player), ["", "bad\u{FFFD}"]);
    assert!(player.is_script_running());
}

/// What it said last is what one wants to know of it.
#[test]
fn the_log_of_a_script_that_failed_is_there() {
    let mut player = player();
    let fails = "(call $log (i32.const 0) (i32.const 7)) unreachable";
    let loaded = player.load_script_data(&wasm(fails, ""), 8.0, 8.0);
    assert!(matches!(loaded, Err(ScriptError::Trap(_))), "{loaded:?}");
    assert_eq!(logged(&mut player), ["started"]);

    player.load_script_data(&wasm("", fails), 8.0, 8.0).unwrap();
    player.tick(16.0).unwrap();
    assert!(!player.is_script_running() && player.script_error().is_some());
    // Also with another in its place, whose lines come after.
    let next = wasm("(call $log (i32.const 16) (i32.const 3))", "");
    player.load_script_data(&next, 8.0, 8.0).unwrap();
    player.unload_script();
    assert_eq!(logged(&mut player), ["started", "né"]);
}

#[test]
fn a_line_is_read_from_the_script_s_own_memory() {
    let _player = player();
    // A long one is cut, and is there up to where that is.
    let ends_outside = "(call $log (i32.const 64511) (i32.const 1025))";
    load(ends_outside, "");
    for (at, len) in [(64_512, 1025), (65_536, 1), (-1, 1), (0, -1)] {
        let line = format!("(call $log (i32.const {at}) (i32.const {len}))");
        let loaded = Script::load(&wasm(&line, ""), [1.0; 2], Assets::default());
        // A length of less than nothing is a long one.
        assert_eq!(loaded.is_ok(), at == 0, "{at} {len}");
    }
}

#[test]
fn a_script_is_told_the_time() {
    let _player = player();
    let update = format!(
        "(i32.store (i32.const {}) (i32.const 77)) (i32.store (i32.const {}) (i32.const 88))
         (call $now (i32.const {TIME}))",
        TIME - 4,
        TIME + 12
    );
    let mut script = load("", &update);
    let before = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs_f64();
    script.update(0.0).unwrap();
    let after = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs_f64();
    let [first, seconds, fraction, offset, last] =
        [-1, 0, 1, 2, 3].map(|nth| script.vm.read(TIME.wrapping_add_signed(4 * nth)));
    assert_eq!([first, last], [77, 88]);
    let time = f64::from(seconds) + f64::from(f32::from_bits(fraction));
    assert!((before - 1e-3..=after + 1e-3).contains(&time), "{time}");
    assert_eq!(offset as i32, super::system::now().offset);
    // Where it is not to be written.
    for at in [65_532, -4] {
        let mut script = load("", &format!("(call $now (i32.const {at}))"));
        assert!(script.update(0.0).is_err(), "{at}");
    }
}

#[test]
fn a_seed_is_the_same_for_a_run() {
    // Logs it as a letter for each four bits, the lowest first.
    let letters: String = (0..8)
        .map(|nth| {
            format!(
                "(i32.store8 (i32.const {}) (i32.add (i32.const 97)
                    (i32.and (i32.const 15) (i32.shr_u (call $seed) (i32.const {})))))",
                SEED + nth,
                4 * nth
            )
        })
        .collect();
    let logs = format!("{letters} (call $log (i32.const {SEED}) (i32.const 8))");
    let wasm = wasm(&logs, &logs);
    let mut player = player();
    let mut run = |seed: Option<u32>| {
        if let Some(seed) = seed {
            player.set_script_seed(seed);
        }
        player.load_script_data(&wasm, 8.0, 8.0).unwrap();
        player.tick(16.0).unwrap();
        let seeds = logged(&mut player);
        assert_eq!(seeds.len(), 2);
        assert_eq!(seeds[0], seeds[1]);
        seeds[0].clone()
    };
    let first = run(None);
    assert!((0..4).any(|_| run(None) != first), "always {first}");
    // From then on it is that of the app.
    assert_eq!(run(Some(0xFFFF_FF20)), "acpppppp");
    assert_eq!(run(None), "acpppppp");
}
