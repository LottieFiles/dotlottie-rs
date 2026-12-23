//! Scripts that have jobs. Where the engine has threads, on all there are.

use super::{link::link_for, link::Sharing, Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

/// Where a script has what it came to.
const AT: u32 = 60_000;

/// A script whose `update` is `body`, and each of its jobs `job` with its number in `$n`.
fn script(more: &str, job: &str, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
        (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.set-position" (func $move (param i32 f32 f32)))
        (memory (export "memory") 5 20) {more}
        (global $node (mut i32) (i32.const 0))
        (global $stack (export "__stack_pointer") (mut i32) (i32.const 50000))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (global.set $node (call $new (i32.const 1))))
        (func (export "dotlottie:script/work@0.1.0#job") (param $n i32) (local $a i32) {job})
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $a i32) (local $b i32) {body}))"#
    );
    wat::parse_str(text).unwrap()
}

fn load(wasm: &[u8]) -> Result<Script, ScriptError> {
    Script::load(wasm, [1.0, 1.0], Assets::default())
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
    player
}

/// What a script has at [`AT`] after `frames`.
fn run(more: &str, job: &str, body: &str, frames: u32) -> Result<u32, ScriptError> {
    let _player = player();
    let mut script = load(&script(more, job, body))?;
    for _ in 0..frames {
        script.update(0.0)?;
    }

    Ok(script.vm.read(AT))
}

/// Adds up the `$b` words after the first page.
const SUM: &str = "(loop $l
    (i32.store (i32.const 60000) (i32.add (i32.load (i32.const 60000))
        (i32.load offset=65536 (i32.mul (local.get $a) (i32.const 4)))))
    (local.set $a (i32.add (local.get $a) (i32.const 1)))
    (br_if $l (i32.lt_u (local.get $a) (local.get $b))))";

#[test]
fn every_job_runs_once_and_is_seen_after() {
    // Each adds one more than its number to a word of its own.
    let job = "(local.set $a (i32.mul (local.get $n) (i32.const 4)))
        (i32.store offset=65536 (local.get $a)
            (i32.add (i32.load offset=65536 (local.get $a)) (i32.add (local.get $n) (i32.const 1))))";
    for count in [1_u32, 2, 7, 64, 1000, 65_535] {
        let body = format!(
            "(i32.store (i32.const {AT}) (i32.const 0)) (local.set $b (i32.const {count}))
             (call $run (local.get $b)) {SUM}"
        );
        let once = (u64::from(count) * (u64::from(count) + 1) / 2) as u32;
        assert_eq!(run("", job, &body, 3), Ok(once.wrapping_mul(3)), "{count}");
    }
    assert_eq!(
        run("", "(unreachable)", "(call $run (i32.const 0))", 3),
        Ok(0)
    );
}

/// Asked for again and again, as threads go to sleep and wake.
#[test]
fn no_round_is_missed() {
    let job = "(i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.const 1))";
    let body = format!(
        "(local.set $b (i32.const 3))
         (loop $rounds
            (local.set $a (i32.const 0))
            (memory.fill (i32.const 65536) (i32.const 0) (i32.const 12))
            (call $run (local.get $b)) {SUM}
            (global.set $rounds (i32.add (global.get $rounds) (i32.const 1)))
            (br_if $rounds (i32.rem_u (global.get $rounds) (i32.const 500))))"
    );
    let more = "(global $rounds (mut i32) (i32.const 0))";
    assert_eq!(run(more, job, &body, 20), Ok(20 * 500 * 3));
}

/// Whatever ran before on the thread it is on.
#[test]
fn a_job_starts_from_the_globals_there_were() {
    let more = "(global $wide (mut i64) (i64.const 0)) (global $real (mut f32) (f32.const 0))";
    let job = "(i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.and
            (i64.eq (global.get $wide) (i64.const 77)) (f32.eq (global.get $real) (f32.const 2.5))))
        (global.set $wide (i64.const 1)) (global.set $real (f32.const 1))";
    let body = format!(
        "(global.set $wide (i64.const 77)) (global.set $real (f32.const 2.5))
         (local.set $b (i32.const 500)) (call $run (local.get $b)) {SUM}
         (if (i64.ne (global.get $wide) (i64.const 77)) (then (unreachable)))"
    );
    assert_eq!(run(more, job, &body, 1), Ok(500));
}

#[test]
fn threads_do_not_share_a_stack() {
    // Fills 4 KiB of its stack with its number, and looks for any other there.
    let job = "(global.set $stack (i32.sub (global.get $stack) (i32.const 4096)))
        (loop $l (i32.store (i32.add (global.get $stack) (local.get $a)) (local.get $n))
            (br_if $l (i32.lt_u (local.tee $a (i32.add (local.get $a) (i32.const 4))) (i32.const 4096))))
        (loop $l (local.set $a (i32.sub (local.get $a) (i32.const 4)))
            (if (i32.ne (i32.load (i32.add (global.get $stack) (local.get $a))) (local.get $n))
                (then (unreachable)))
            (br_if $l (local.get $a)))
        (i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.const 1))";
    let body = format!("(local.set $b (i32.const 4000)) (call $run (local.get $b)) {SUM}");
    assert_eq!(run("", job, &body, 5), Ok(5 * 4000));
}

/// The memory grows between rounds, and what jobs wrote before is still there.
#[test]
fn a_script_with_jobs_can_grow() {
    let job = "(i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (local.get $n))";
    let body = "(local.set $a (memory.grow (i32.const 2)))
        (if (i32.eq (local.get $a) (i32.const -1)) (then (unreachable)))
        (local.set $b (i32.mul (local.get $a) (i32.const 65536)))
        (i32.store offset=131068 (local.get $b) (i32.const 5))
        (call $run (i32.const 100))
        (i32.store (i32.const 60000) (i32.add (i32.load offset=131068 (local.get $b))
            (i32.load (i32.const 65932))))";
    assert_eq!(run("", job, body, 3), Ok(5 + 99));
}

/// It stops the script, whichever thread it is on, and not the player.
#[test]
fn a_bad_job_stops_the_script() {
    let _player = player();
    for job in [
        "(call $move (global.get $node) (f32.const 1) (f32.const 2))",
        "(drop (call $new (i32.const 1)))",
        "(call $run (i32.const 2))",
        "(drop (memory.grow (i32.const 1)))",
        "(i32.store (i32.const -8) (i32.const 0))",
        "(unreachable)",
    ] {
        for which in [0, 40] {
            let job = format!("(if (i32.eq (local.get $n) (i32.const {which})) (then {job}))");
            let mut script = load(&script("", &job, "(call $run (i32.const 64))")).unwrap();
            let ran = script.update(0.0);
            assert!(
                matches!(ran, Err(ScriptError::Trap(_) | ScriptError::Refused(_))),
                "{job}: {ran:?}"
            );
        }
    }
    let many = load(&script("", "", "(call $run (i32.const 65536))"))
        .unwrap()
        .update(0.0);
    assert_eq!(many, Err(ScriptError::Refused("more than 65,535 jobs")));
}

#[test]
fn a_job_that_does_not_return_is_stopped() {
    for which in [0, 40] {
        let job = format!("(loop $l (br_if $l (i32.eq (local.get $n) (i32.const {which}))))");
        let ran = run("", &job, "(call $run (i32.const 64))", 1);
        assert_eq!(ran, Err(ScriptError::OutOfFuel));
    }
    // Nor do jobs that each return get more between them than the script has.
    let job = "(loop $l (br_if $l (i32.lt_u
        (local.tee $a (i32.add (local.get $a) (i32.const 1))) (i32.const 20000))))";
    let ran = run("", job, "(call $run (i32.const 65535))", 1);
    assert_eq!(ran, Err(ScriptError::OutOfFuel));
}

/// One of the jobs is done on the player's thread, on top of what `update` has of its stack.
#[test]
fn a_job_deep_in_an_update_fits_on_a_small_thread() {
    const ENDLESS: u32 = u32::MAX;

    // Each goes so many calls deep, and says how deep it is by then.
    let deep = |name: &str, at: u32, to: u32, then: &str| {
        let kept = "(f64.convert_i32_u (local.get $n)) ".repeat(64);
        let used = "(f64.add) ".repeat(63);
        format!(
            "(func ${name} (param $n i32) (result f64) (i32.store (i32.const {at}) (local.get $n))
                (if (i32.eq (local.get $n) (i32.const {to})) (then {then} (return (f64.const 0))))
                {kept} (call ${name} (i32.add (local.get $n) (i32.const 1))) {used} f64.add)"
        )
    };
    let wasm = |update: u32, job: u32| {
        let update = deep("update", AT, update, "(call $run (i32.const 1))");
        let more = update + &deep("job", AT + 4, job, "");
        let [job, update] =
            ["job", "update"].map(|of| format!("(drop (call ${of} (i32.const 1)))"));
        script(&more, &job, &update)
    };
    let _player = player();
    let deepest = |update, job| {
        let mut script = load(&wasm(update, job)).unwrap();
        let ran = script.update(0.0);
        assert!(
            matches!(ran, Err(ScriptError::Trap(_) | ScriptError::Refused(_))),
            "{ran:?}"
        );
        [AT, AT + 4].map(|at| script.vm.read(at))
    };
    let [update, _] = deepest(ENDLESS, 1);
    let [_, job] = deepest(1, ENDLESS);
    assert!(update > 50 && job > 50, "{update} {job}");
    std::thread::scope(|scope| {
        let small = std::thread::Builder::new().stack_size(384 << 10);
        let run = || load(&wasm(update - 1, job - 1)).unwrap().update(0.0);
        let ran = small.spawn_scoped(scope, run).unwrap().join().unwrap();
        assert!(ran.is_ok(), "{ran:?}");
    });
}

#[test]
fn jobs_need_a_job_and_a_stack() {
    let module = |more: &str| {
        let text = format!(
            r#"(module (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
            (memory (export "memory") 1) {more}
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#
        );
        link_for(&wat::parse_str(text).unwrap(), Sharing::Lent).map(drop)
    };
    let job = r#"(func (export "dotlottie:script/work@0.1.0#job") (param i32))"#;
    assert_eq!(module(""), Err(ScriptError::MissingExport("work.job")));
    assert_eq!(module(job), Ok(()));
    let ran = module(&format!("{job} (global (mut i32) (i32.const 0))"));
    assert!(matches!(ran, Err(ScriptError::Unsupported(_))), "{ran:?}");
}

/// One that has none is the same module, wherever its memory would be from.
#[test]
fn a_script_without_jobs_is_linked_as_ever() {
    let wasm = wat::parse_str(
        r#"(module (memory (export "memory") 1) (data (i32.const 8) "abc")
        (func (export "dotlottie:script/work@0.1.0#job") (param i32))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (drop (memory.grow (i32.const 1)))))"#,
    )
    .unwrap();
    let link = |sharing| link_for(&wasm, sharing).unwrap();
    let lent = link(Sharing::Lent);
    assert_eq!(lent.jobs, None);
    for is_shared in [false, true] {
        assert_eq!(link(Sharing::Imported { is_shared }).code, lent.code);
    }
}
