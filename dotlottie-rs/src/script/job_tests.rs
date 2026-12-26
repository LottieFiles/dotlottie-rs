//! Scripts that have jobs. Where the engine has threads, on all there are.

use super::{link::link_for, link::Sharing, Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

/// Where a script has what it came to.
const AT: u32 = 60_000;

/// A script whose `update` is `body`, and each of its jobs `job` with its number in `$n`.
fn script(more: &str, job: &str, body: &str) -> Vec<u8> {
    script_in([5, 20], more, job, body)
}

/// One whose memory has at least and at most so many pages.
fn script_in([least, most]: [u32; 2], more: &str, job: &str, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
        (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.set-position" (func $move (param i32 f32 f32)))
        (memory (export "memory") {least} {most}) {more}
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
    let _limit = super::tests::Limit::new();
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
fn jobs_need_a_job() {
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
}

/// What stops a job that needs more than its stack, wherever it runs. What is next to the
/// stack is as it was.
#[test]
fn a_job_has_so_much_stack_and_no_more() {
    // The first stack is after the 5 pages of the script. With one job there is no other.
    const END: u32 = 5 << 16;
    const ROOM: u32 = 65_536 - 128;
    let over = Err(ScriptError::Trap(
        "a job needs more than its 64 KiB of stack".into(),
    ));
    let _player = player();
    // Takes so much, writes the `$below` bytes under it as a function that calls no other
    // may, and a word `$at` bytes above.
    let more = "(func $take (param $size i32) (param $below i32) (param $at i32) (local $to i32)
            (global.set $stack (local.tee $to (i32.sub (global.get $stack) (local.get $size))))
            (memory.fill (i32.sub (local.get $to) (local.get $below)) (i32.const 85) (local.get $below))
            (i32.store (i32.add (local.get $to) (local.get $at)) (i32.const 0x55555555)))
        (func $down (global.set $stack (i32.sub (global.get $stack) (i32.const 1024)))
            (memory.fill (global.get $stack) (i32.const 85) (i32.const 1024))
            (call $down))";
    let take = |size: u32, below: u32, at: u32| {
        format!("(call $take (i32.const {size}) (i32.const {below}) (i32.const {at}))")
    };
    let fits = take(ROOM, 128, 0);
    for (job, is_over) in [
        (fits.as_str(), false),
        (&take(ROOM + 16, 128, 0), true),
        // Past 0, from where the word would be back in what the script has.
        (&take(10 << 20, 0, (10 << 20) - 200_000), true),
        (&take(1 << 30, 0, (1 << 30) - 200_000), true),
        ("(call $down)", true),
    ] {
        for (count, which) in [(1, 0), (64, 0), (64, 40)] {
            let job = format!("(if (i32.eq (local.get $n) (i32.const {which})) (then {job}))");
            let run = format!("(call $run (i32.const {count}))");
            let mut script = load(&script(more, &job, &run)).unwrap();
            let ran = script.update(0.0);
            let wanted = if is_over { over.clone() } else { Ok(()) };
            assert_eq!(ran.map(drop), wanted, "{job}");
            // The script has nothing but zeros.
            let own = (0..END).step_by(4);
            let written = own
                .filter(|&at| script.vm.read(at) != 0)
                .collect::<Vec<_>>();
            assert!(written.is_empty(), "{job}: {written:?}");
            if count == 1 {
                let lowest = if is_over && !job.contains("down") {
                    0
                } else {
                    0x5555_5555
                };
                let lowest_at = END + if is_over { 1024 } else { 0 };
                assert_eq!(script.vm.read(lowest_at), lowest, "{job}");
            }
        }
    }
}

/// Outside of jobs a script has the stack it was linked with, as large as that is.
#[test]
fn a_script_with_jobs_has_its_own_stack_besides() {
    let more = "(global $deep (mut i32) (i32.const 0))";
    let body = "(global.set $stack (i32.sub (global.get $stack) (i32.const 49984)))
        (i32.store (global.get $stack) (i32.const 7))
        (call $run (i32.const 64))
        (i32.store (i32.const 60000) (i32.load (global.get $stack)))
        (global.set $stack (i32.add (global.get $stack) (i32.const 49984)))";
    // Had a job gone on below that, it would be past 0.
    let job = "(global.set $stack (i32.sub (global.get $stack) (i32.const 4096)))
        (i32.store (global.get $stack) (i32.const 9))";
    assert_eq!(run(more, job, body, 3), Ok(7));
}

#[test]
fn the_stack_pointer_is_found() {
    let linked = |more: &str, body: &str| {
        let text = format!(
            r#"(module (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
            (memory (export "memory") 2) {more}
            (func (export "dotlottie:script/work@0.1.0#job") (param i32))
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
                (local $a i32) {body}))"#
        );
        let script = link_for(&wat::parse_str(text).unwrap(), Sharing::Lent)?;
        // Which of the script's globals it is: the byte after the name and the kind.
        let name = super::link::STACK.as_bytes();
        let at = script.code.windows(name.len()).position(|at| at == name);
        Ok(at.map(|at| script.code[at + name.len() + 1]))
    };
    let stack = "(global $s (mut i32) (i32.const 66560))";
    let other = "(global $o (mut i32) (i32.const 1024))";
    // What `clang` and `rustc` write, optimized or not, and for aligned variables.
    let frame = "global.get $s i32.const 112 i32.sub local.tee $a global.set $s";
    for body in [
        frame,
        "global.get $s i32.const 288 i32.sub local.set $a local.get $a global.set $s",
        "global.get $s local.tee $a i32.const 128 i32.sub i32.const -64 i32.and global.set $s",
        "global.get $s i32.const 96 i32.sub local.tee $a i32.load drop",
    ] {
        assert_eq!(linked(stack, body), Ok(Some(0)), "{body}");
        let both = format!("{other} {stack}");
        assert_eq!(linked(&both, body), Ok(Some(1)), "{body}");
    }
    assert_eq!(linked("", ""), Ok(None));
    // One that is only there.
    assert_eq!(linked(stack, ""), Ok(None));
    assert_eq!(linked(stack, "i32.const 8 global.set $s"), Ok(None));

    // It is not guessed: a heap that grows up, a count, what starts elsewhere, or two.
    let both = format!("{stack} {other}");
    let two = format!("{frame} {}", frame.replace("$s", "$o"));
    for (more, body) in [
        (stack, "global.get $s i32.const 112 i32.add global.set $s"),
        (stack, "global.get $s i32.const 1 i32.sub global.set $s"),
        (stack, "global.get $s i32.const -16 i32.sub global.set $s"),
        (stack, "global.get $s global.set $s"),
        ("(global $s (mut i32) (i32.const 0))", frame),
        ("(global $s (mut i32) (i32.const 1000))", frame),
        ("(global $s (mut i32) (i32.const 131088))", frame),
        (&both, &two),
    ] {
        let ran = linked(more, body);
        assert!(
            matches!(ran, Err(ScriptError::Unsupported(why)) if why.contains("--export=__stack_pointer")),
            "{more} {body}: {ran:?}"
        );
    }
    // A script that says is not doubted.
    let told = format!(r#"{both} (export "__stack_pointer" (global $o))"#);
    assert_eq!(linked(&told, &two), Ok(Some(1)));
}

/// It took 5 seconds when each global was looked for among all that were read.
#[test]
fn many_globals_do_not_hold_up_the_linker() {
    const COUNT: u32 = 200_000;

    let reads = (0..COUNT).map(|n| format!("global.get {n} i32.const 16 i32.sub drop "));
    let text = format!(
        r#"(module (import "dotlottie:script/jobs@0.1.0" "run" (func (param i32)))
        (memory (export "memory") 2)
        (func (export "dotlottie:script/work@0.1.0#job") (param i32))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32) {})
        {})"#,
        reads.collect::<String>(),
        "(global (mut i32) (i32.const 1024))".repeat(COUNT as usize)
    );
    let wasm = wat::parse_str(text).unwrap();
    let start = std::time::Instant::now();
    let ran = link_for(&wasm, Sharing::Lent).map(drop);
    assert!(matches!(ran, Err(ScriptError::Unsupported(_))), "{ran:?}");
    assert!(start.elapsed().as_secs_f32() < 1.0, "{:?}", start.elapsed());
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

/// A script that has `count` jobs each frame, of which each adds one to a word of its own
/// after having gone round `turns` times.
fn counting(count: u32, turns: u32) -> Vec<u8> {
    let job = format!(
        "(loop $l (local.set $a (i32.add (local.get $a) (i32.const 1)))
            (br_if $l (i32.lt_u (local.get $a) (i32.const {turns}))))
         (local.set $a (i32.mul (local.get $n) (i32.const 4)))
         (i32.store offset=65536 (local.get $a)
            (i32.add (i32.load offset=65536 (local.get $a)) (i32.const 1)))"
    );
    let body = format!(
        "(i32.store (i32.const {AT}) (i32.const 0)) (local.set $b (i32.const {count}))
         (call $run (local.get $b)) {SUM}"
    );
    script("", &job, &body)
}

/// Players that an app has on threads of its own ask at the same time, and all have the
/// same threads for their jobs.
#[test]
fn scripts_have_jobs_at_the_same_time() {
    std::thread::scope(|scope| {
        for app in 1..=4 {
            scope.spawn(move || {
                let _player = player();
                let (count, wasm) = (16 * app, counting(16 * app, 200));
                for _ in 0..8 {
                    let mut script = load(&wasm).unwrap();
                    for frame in 1..=100 {
                        script.update(0.0).unwrap();
                        assert_eq!(script.vm.read(AT), frame * count);
                    }
                }
            });
        }
    });
}

/// Also while a thread is still making what it runs jobs with, and while the jobs of
/// another script run.
#[test]
fn a_script_goes_while_others_run() {
    let is_over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _player = player();
            let mut script = load(&counting(64, 2000)).unwrap();
            let mut frames = 0;
            while !is_over.load(std::sync::atomic::Ordering::Relaxed) {
                script.update(0.0).unwrap();
                frames += 1;
                assert_eq!(script.vm.read(AT), frames * 64);
            }
        });
        let _player = player();
        let wasm = counting(8, 1);
        for nth in 0..200 {
            let mut script = load(&wasm).unwrap();
            for frame in 1..=nth % 3 {
                script.update(0.0).unwrap();
                assert_eq!(script.vm.read(AT), frame * 8);
            }
        }
        is_over.store(true, std::sync::atomic::Ordering::Relaxed);
    });
}

/// One that fails leaves the threads to the others.
#[test]
fn a_job_that_fails_stops_no_other_script() {
    let _player = player();
    let mut well = load(&counting(32, 10)).unwrap();
    for frame in 1..=50 {
        let mut ill = load(&script("", "(unreachable)", "(call $run (i32.const 9))")).unwrap();
        assert!(matches!(ill.update(0.0), Err(ScriptError::Trap(_))));
        well.update(0.0).unwrap();
        assert_eq!(well.vm.read(AT), frame * 32);
    }
}

/// What it is told of its memory is what it is told without jobs, and whatever it does with
/// that keeps clear of the stacks.
#[test]
fn a_script_is_not_told_of_the_stacks() {
    // Writes to all of a stack, of all threads there are.
    const JOB: &str = "(memory.fill (i32.sub (global.get $stack) (i32.const 65000))
            (i32.const 170) (i32.const 65000))
        (i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.const 1))";
    let sizes = format!(
        "(if (i32.ne (memory.size) (i32.const 5)) (then (unreachable)))
         (call $run (i32.const 200))
         (if (i32.ne (memory.size) (i32.const 5)) (then (unreachable)))
         (if (i32.ne (memory.grow (i32.const 0)) (i32.const 5)) (then (unreachable)))
         (i32.store (i32.const {AT}) (memory.size))"
    );
    assert_eq!(run("", JOB, &sizes, 3), Ok(5));

    // Takes all that there is, before the first job as well, and has it be as it left it.
    const ALL: &str = "(memory.fill (i32.const 65536) (i32.const 85)
            (i32.sub (i32.shl (memory.size) (i32.const 16)) (i32.const 65536)))";
    // Looks for a word that is not `$b` from `$a` to the end.
    const LOOK: &str = "(loop $l
            (if (i32.ne (i32.load (local.get $a)) (local.get $b)) (then (unreachable)))
            (local.set $a (i32.add (local.get $a) (i32.const 4)))
            (br_if $l (i32.lt_u (local.get $a) (i32.shl (memory.size) (i32.const 16)))))";
    // Past what the jobs themselves write.
    let look = |from: &str, word: u32| {
        format!("(local.set $a {from}) (local.set $b (i32.const {word})) {LOOK}")
    };
    let kept = look("(i32.const 66336)", 0x5555_5555);
    let takes = format!(
        "{ALL} (call $run (i32.const 200)) {kept}
         (drop (memory.grow (i32.const 1))) {ALL} (call $run (i32.const 200)) {kept}
         (i32.store (i32.const {AT}) (memory.size))"
    );
    assert_eq!(run("", JOB, &takes, 4), Ok(9));

    // What it grows by is zeros, though stacks were there. By less than those have, by as
    // much and by more, and by more than it may, which leaves all as it was.
    for more in [1_u32, 7, 8, 9, 15] {
        let grows = format!(
            "(call $run (i32.const 200))
             (local.set $b (i32.shl (memory.size) (i32.const 16)))
             (if (i32.eq (memory.grow (i32.const {more})) (i32.const -1)) (then (unreachable)))
             {} (call $run (i32.const 200)) (local.set $b (i32.shl (memory.size) (i32.const 16)))
             (if (i32.ne (memory.grow (i32.const 100)) (i32.const -1)) (then (unreachable)))
             (if (i32.ne (local.get $b) (i32.shl (memory.size) (i32.const 16)))
                (then (unreachable)))
             {} (i32.store (i32.const {AT}) (memory.size))",
            look("(local.get $b)", 0),
            look("(i32.const 327680)", 0),
        );
        assert_eq!(run("", JOB, &grows, 1), Ok(5 + more), "{more}");
    }
}

/// The stacks take nothing of what a script may have: not of a memory that never grows, and
/// not of the 256 MiB that are the most.
#[test]
fn a_script_with_jobs_has_all_the_memory_it_asks_for() {
    let _player = player();
    for (least, most) in [(5, 5), (5, 4096), (4096, 4096)] {
        // Writes to the last word of its memory, which is to be there after the jobs.
        let body = format!(
            "(if (i32.lt_u (memory.size) (i32.const {most})) (then
                (drop (memory.grow (i32.sub (i32.const {most}) (memory.size))))))
             (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then (unreachable)))
             (local.set $a (i32.sub (i32.shl (memory.size) (i32.const 16)) (i32.const 4)))
             (i32.store (local.get $a) (i32.const 7))
             (call $run (i32.const 200))
             (if (i32.ne (i32.load (local.get $a)) (i32.const 7)) (then (unreachable)))
             (i32.store (i32.const {AT}) (memory.size))"
        );
        let job = "(i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.const 1))";
        let mut script = load(&script_in([least, most], "", job, &body)).unwrap();
        for _ in 0..2 {
            script.update(0.0).unwrap();
        }
        assert_eq!(script.vm.read(AT), most, "{least} {most}");

        // Only the stacks are after it.
        let past = format!("{body} (i32.store offset=524292 (local.get $a) (i32.const 1))");
        let mut script = load(&script_in([least, most], "", job, &past)).unwrap();
        assert!(script.update(0.0).is_err(), "{least} {most}");
    }
}

/// As deep as the `.wit` says a function may call itself, in a job and out of one. Walrus has
/// less room than that.
#[cfg(not(script_walrus))]
#[test]
fn a_script_may_call_itself_as_deep_as_the_contract_says() {
    const CALLS: u32 = 250;
    const VALUES: usize = 8;

    let _player = player();
    // Has so many numbers in each call that it needs after the next.
    let params = "f64 ".repeat(VALUES);
    let get: String = (0..VALUES)
        .map(|nth| format!("(local.get {nth}) "))
        .collect();
    let more = format!(
        "(func $deep (param {params}) (param $left i32) (result f64)
            (if (i32.eqz (local.get $left)) (then (return (f64.const 0))))
            (call $deep {get} (i32.sub (local.get $left) (i32.const 1)))
            {get} {})",
        "f64.add ".repeat(VALUES)
    );
    let ones = "(f64.const 1) ".repeat(VALUES);
    // The first call has the others under it, and the last adds nothing.
    let deep = format!(
        "(if (f64.ne (call $deep {ones} (i32.const {CALLS})) (f64.const {}))
            (then (unreachable)))",
        VALUES * CALLS as usize
    );
    let update = format!("(call $run (i32.const 40)) {deep}");
    let ran = load(&script(&more, &deep, &update)).unwrap().update(0.0);
    assert!(ran.is_ok(), "{ran:?}");
}
