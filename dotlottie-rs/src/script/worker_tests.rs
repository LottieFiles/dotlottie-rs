//! Scripts that have workers.

use std::time::{Duration, Instant};

use super::tests::Limit;
use super::{Script, ScriptError};
use crate::assets::Assets;
use crate::{ColorSpace, Player};

/// Where a script has what it came to.
const AT: u32 = 60_000;
/// Where it has room for what it is given, and where it is told of that.
const ROOM: &str = "(func (export \"cabi_realloc\") (param i32 i32 i32 i32) (result i32)
    (i32.const 131072))";

/// A script whose `update` is `body`. In a worker `message` is done with one of `$len`
/// bytes at `$at`.
fn script(more: &str, message: &str, body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
        (import "dotlottie:script/workers@0.1.0" "[constructor]worker" (func $new (result i32)))
        (import "dotlottie:script/workers@0.1.0" "[method]worker.post" (func $post (param i32 i32 i32)))
        (import "dotlottie:script/workers@0.1.0" "[method]worker.poll" (func $poll (param i32 i32)))
        (import "dotlottie:script/workers@0.1.0" "[resource-drop]worker" (func $drop (param i32)))
        (import "dotlottie:script/workers@0.1.0" "answer" (func $answer (param i32 i32)))
        (import "dotlottie:script/jobs@0.1.0" "run" (func $run (param i32)))
        (import "dotlottie:script/scene@0.1.0" "[constructor]node" (func $node (param i32) (result i32)))
        (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
        (memory (export "memory") 40 60) {more}
        (global $worker (mut i32) (i32.const 0))
        (global $count (mut i32) (i32.const 0))
        (global $stack (export "__stack_pointer") (mut i32) (i32.const 50000))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (global.set $worker (call $new)))
        (func (export "dotlottie:script/work@0.1.0#job") (param $n i32)
            (i32.store offset=65536 (i32.mul (local.get $n) (i32.const 4)) (i32.const 1)))
        (func (export "dotlottie:script/inbox@0.1.0#message") (param $at i32) (param $len i32)
            (local $a i32) {message})
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $a i32) (local $b i32) {body}))"#
    );
    wat::parse_str(text).unwrap()
}

/// Posts `bytes` bytes at 0, once.
fn post_once(bytes: u32) -> String {
    format!(
        "(if (i32.eqz (global.get $count)) (then
            (global.set $count (i32.const 1))
            (call $post (global.get $worker) (i32.const 0) (i32.const {bytes}))))"
    )
}

fn player() -> Player {
    let mut player = Player::new();
    player.set_sw_target(64, 64, ColorSpace::ABGR8888).unwrap();
    player
}

fn load(wasm: &[u8]) -> Result<Script, ScriptError> {
    Script::load(wasm, [1.0, 1.0], Assets::default())
}

/// Runs frames until the script has something at [`AT`], and answers that.
fn wait(script: &mut Script) -> Result<u32, ScriptError> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        script.update(0.0)?;
        let came = script.vm.read(AT);
        if came != 0 {
            return Ok(came);
        }
        std::thread::sleep(Duration::from_micros(200));
    }

    panic!("no answer")
}

fn run(more: &str, message: &str, body: &str) -> Result<u32, ScriptError> {
    let _player = player();

    wait(&mut load(&script(more, message, body))?)
}

/// Each has its own memory, that stays, and answers in the order it was asked.
#[test]
fn a_worker_answers_in_order_and_keeps_what_it_has() {
    // It adds what it is sent to a sum, and answers that. Where the script would see it, if
    // they had one memory, is nothing.
    let message = "(i32.store (i32.const 40000)
            (i32.add (i32.load (i32.const 40000)) (i32.load (local.get $at))))
        (call $answer (i32.const 40000) (i32.const 4))";
    // Sends 1, 2, 3 and so on, and counts the answers that are those sums.
    let body = "(global.set $count (i32.add (global.get $count) (i32.const 1)))
        (if (i32.le_u (global.get $count) (i32.const 200)) (then
            (i32.store (i32.const 0) (global.get $count))
            (call $post (global.get $worker) (i32.const 0) (i32.const 4))
            (i32.store (i32.const 0) (i32.const 0))))
        (block $none (loop $more
            (call $poll (global.get $worker) (i32.const 16))
            (br_if $none (i32.eqz (i32.load (i32.const 16))))
            (if (i32.ne (i32.load (i32.const 24)) (i32.const 4)) (then (unreachable)))
            (global.set $got (i32.add (global.get $got) (i32.const 1)))
            (global.set $sum (i32.add (global.get $sum) (global.get $got)))
            (if (i32.ne (i32.load (i32.load (i32.const 20))) (global.get $sum)) (then (unreachable)))
            (br $more)))
        (if (i32.load (i32.const 40000)) (then (unreachable)))
        (if (i32.eq (global.get $got) (i32.const 200))
            (then (i32.store (i32.const 60000) (global.get $sum))))";
    let more = format!(
        "{ROOM} (global $got (mut i32) (i32.const 0)) (global $sum (mut i32) (i32.const 0))"
    );
    assert_eq!(run(&more, message, body), Ok(200 * 201 / 2));
}

/// A worker starts from the script's data, as it was before anything ran.
#[test]
fn a_worker_starts_anew() {
    let more = format!("{ROOM} (data (i32.const 100) \"\\07\\00\\00\\00\")");
    let message = "(call $answer (i32.const 100) (i32.const 4))";
    let body = format!(
        "(i32.store (i32.const 100) (i32.const 9)) {}
         (call $poll (global.get $worker) (i32.const 16))
         (if (i32.load (i32.const 16))
            (then (i32.store (i32.const {AT}) (i32.load (i32.load (i32.const 20))))))",
        post_once(0)
    );
    assert_eq!(run(&more, message, &body), Ok(7));
}

/// As it is there from the next frame on.
#[test]
fn nothing_is_answered_within_a_frame() {
    let message = "(call $answer (i32.const 0) (i32.const 0))";
    // Asks so long that it was surely answered. Says how many frames it took.
    let body = format!(
        "{} (local.set $a (i32.const 100000))
         (loop $l
            (call $poll (global.get $worker) (i32.const 16))
            (if (i32.load (i32.const 16)) (then
                (if (i32.eqz (global.get $frames)) (then (unreachable)))
                (if (i32.load (i32.const 24)) (then (unreachable)))
                (i32.store (i32.const {AT}) (global.get $frames)) (return)))
            (br_if $l (local.tee $a (i32.sub (local.get $a) (i32.const 1)))))
         (global.set $frames (i32.add (global.get $frames) (i32.const 1)))",
        post_once(0)
    );
    let more = format!("{ROOM} (global $frames (mut i32) (i32.const 0))");
    assert!(run(&more, message, &body).is_ok());
}

/// Longer than a tape, and answered more than once.
#[test]
fn a_message_can_be_long() {
    // Answers the first of its bytes, and then all of them.
    let message = "(call $answer (local.get $at) (i32.const 1))
        (call $answer (local.get $at) (local.get $len))";
    let body = format!(
        "(memory.fill (i32.const 0) (i32.const 5) (i32.const 50000)) {}
         (block $none (loop $more
            (call $poll (global.get $worker) (i32.const 50000))
            (br_if $none (i32.eqz (i32.load (i32.const 50000))))
            (local.set $a (i32.load (i32.const 50004))) (local.set $b (i32.load (i32.const 50008)))
            (if (i32.eq (local.get $b) (i32.const 1))
                (then (global.set $first (i32.load8_u (local.get $a))))
                (else (i32.store (i32.const {AT}) (i32.add (local.get $b) (i32.add
                    (global.get $first)
                    (i32.load8_u (i32.add (local.get $a) (i32.const 49999))))))))
            (br $more)))",
        post_once(1_000_000)
    );
    let more = format!("{ROOM} (global $first (mut i32) (i32.const 0))");
    assert_eq!(run(&more, message, &body), Ok(1_000_010));
}

/// Whatever stops a worker stops its script, which says why.
#[test]
fn a_worker_that_fails_stops_the_script() {
    use super::workers::APART;

    let fails = |more: &str, message: &str| run(more, message, &post_once(4)).unwrap_err();
    let refused = ScriptError::Refused(APART);
    let trap = fails(ROOM, "(unreachable)");
    assert!(
        matches!(&trap, ScriptError::Trap(why) if why.starts_with("in a worker, ")),
        "{trap}"
    );
    let limit = Limit::new();
    assert_eq!(fails(ROOM, "(loop $l (br $l))"), ScriptError::OutOfFuel);
    drop(limit);
    for call in [
        "(drop (call $node (i32.const 1)))",
        "(call $fill (i32.const 7) (i32.const 7))",
        "(call $fill (i32.const 7) (i32.const 7)) (call $answer (i32.const 0) (i32.const 0))",
        "(call $run (i32.const 4))",
        "(drop (call $new))",
        "(call $post (i32.const 1) (i32.const 0) (i32.const 0))",
        "(call $answer (i32.const 0) (i32.const -1))",
        "(call $answer (i32.const 4000000) (i32.const 4))",
    ] {
        let why = fails(ROOM, call);
        let is_refused = matches!(why, ScriptError::Refused(_));
        assert!(
            is_refused && (why == refused || call.contains("$answer")),
            "{call}: {why}"
        );
    }
    // Its room is outside its memory.
    let room = ROOM.replace("131072", "3932159");
    let message = fails(&room, "");
    assert_eq!(message, ScriptError::Refused(super::host::OUTSIDE));
    // As it starts.
    let more = format!(
        "{ROOM} (func (export \"_initialize\") (if (global.get $is) (then (unreachable))))
        (global $is i32 (i32.const 0))"
    );
    assert_eq!(
        run(
            &more,
            "(call $answer (i32.const 0) (i32.const 0))",
            &post_once(0).replace(
                "(global.set $count (i32.const 1))",
                "(global.set $count (i32.const 1)) (i32.store (i32.const 60000) (i32.const 3))"
            )
        ),
        Ok(3)
    );
}

#[test]
fn only_a_worker_answers() {
    let body = "(call $answer (i32.const 0) (i32.const 0))";
    assert!(matches!(run(ROOM, "", body), Err(ScriptError::Refused(_))));
}

#[test]
fn what_a_script_with_workers_exports() {
    let missing = |text: &str, wanted| {
        let _player = player();
        let error = load(&wat::parse_str(text).unwrap()).err();
        assert_eq!(error, Some(ScriptError::MissingExport(wanted)));
    };
    let text = |more: &str| {
        format!(
            r#"(module (import "dotlottie:script/workers@0.1.0" "[constructor]worker" (func (result i32)))
            (memory (export "memory") 1) {more}
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#
        )
    };
    missing(&text(""), "cabi_realloc");
    missing(&text(ROOM), "inbox.message");
}

#[test]
fn there_are_only_so_many_workers() {
    let made = |count: u32, body: &str| {
        let more = format!(
            "{ROOM} (func $make (local $a i32) (loop $l (local.set $a (i32.add (local.get $a) (i32.const 1)))
                {body} (br_if $l (i32.lt_u (local.get $a) (i32.const {count})))))"
        );
        let update = "(call $make) (i32.store (i32.const 60000) (i32.const 1))";
        run(&more, "", update)
    };
    // One is made in `init`.
    assert_eq!(made(15, "(drop (call $new))"), Ok(1));
    let many = ScriptError::Refused("more than 16 workers");
    assert_eq!(made(16, "(drop (call $new))"), Err(many));
    // Those that were dropped are not counted.
    let each = "(global.set $worker (call $new)) (call $post (global.get $worker) (i32.const 0)
        (i32.const 8)) (call $drop (global.get $worker))";
    assert_eq!(made(300, each), Ok(1));
    let gone = "(call $drop (global.get $worker)) (call $post (global.get $worker) (i32.const 0)
        (i32.const 0))";
    assert!(matches!(made(1, gone), Err(ScriptError::Refused(_))));
}

#[test]
fn only_so_many_messages_wait() {
    use super::workers::{TOO_LONG, TOO_MANY, TOO_MANY_ANSWERS};

    // One takes long enough.
    let slow = "(loop $l (br_if $l (i32.lt_u (local.tee $a (i32.add (local.get $a) (i32.const 1)))
        (i32.const 30000000))))";
    let many = |count: u32, len: u32| {
        format!(
            "(loop $l (call $post (global.get $worker) (i32.const 0) (i32.const {len}))
                (br_if $l (i32.lt_u (local.tee $a (i32.add (local.get $a) (i32.const 1)))
                    (i32.const {count})))) (i32.store (i32.const {AT}) (i32.const 1))"
        )
    };
    let refused = |why| Err(ScriptError::Refused(why));
    assert_eq!(run(ROOM, slow, &many(1000, 4)), Ok(1));
    assert_eq!(run(ROOM, slow, &many(1100, 4)), refused(TOO_MANY));
    assert_eq!(run(ROOM, slow, &many(80, 1 << 20)), refused(TOO_MANY));
    let long = super::workers::Held::default().add((16 << 20) + 1, TOO_MANY);
    assert_eq!(long, Err(TOO_LONG));

    let chatty = "(loop $l (call $answer (i32.const 0) (i32.const 0)) (br $l))";
    assert_eq!(run(ROOM, chatty, &post_once(0)), refused(TOO_MANY_ANSWERS));
}

/// Nobody waits for a worker that is at something, and it goes on to no other.
#[test]
fn a_script_goes_while_its_worker_works() {
    let _limit = Limit::new();
    let _player = player();
    let forever = script(ROOM, "(loop $l (br $l))", &post_once(0));
    for _ in 0..3 {
        let mut script = load(&forever).unwrap();
        script.update(0.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let start = Instant::now();
        drop(script);
        assert!(start.elapsed() < Duration::from_millis(100));
    }
    // Others still have theirs.
    let echo = "(call $answer (i32.const 0) (i32.const 0))";
    let body = format!(
        "{} (call $poll (global.get $worker) (i32.const 16))
         (i32.store (i32.const {AT}) (i32.load (i32.const 16)))",
        post_once(0)
    );
    assert_eq!(run(ROOM, echo, &body), Ok(1));
}

/// One that makes and drops workers which do not end gets no more threads by it.
#[test]
fn dropped_workers_do_not_add_threads() {
    let _limit = Limit::new();
    let body = "(call $drop (global.get $worker)) (global.set $worker (call $new))
        (call $post (global.get $worker) (i32.const 0) (i32.const 0))";
    let _player = player();
    let mut script = load(&script(ROOM, "(loop $l (br $l))", body)).unwrap();
    for _ in 0..40 {
        script.update(0.0).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        assert!(super::runtime::workers::threads() < super::link::MAX_LANES);
    }
    drop(script);
    // And they end.
    let start = Instant::now();
    while super::runtime::workers::threads() > 0 {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The same module has jobs, which run while a worker does, and none in the worker.
#[test]
fn a_script_has_jobs_and_workers() {
    let message =
        "(loop $l (br_if $l (i32.lt_u (local.tee $a (i32.add (local.get $a) (i32.const 1)))
            (i32.const 1000000))))
        (i32.store (i32.const 0) (i32.add (i32.load (local.get $at)) (i32.load (i32.const 65536))))
        (call $answer (i32.const 0) (i32.const 4))";
    let body = format!(
        "(i32.store (i32.const 0) (i32.const 77)) {} (call $run (i32.const 64))
         (if (i32.ne (i32.load (i32.const 65788)) (i32.const 1)) (then (unreachable)))
         (call $poll (global.get $worker) (i32.const 16))
         (if (i32.load (i32.const 16))
            (then (i32.store (i32.const {AT}) (i32.load (i32.load (i32.const 20))))))",
        post_once(4)
    );
    assert_eq!(run(ROOM, message, &body), Ok(77));
}

/// Apps with players on threads of their own share the threads of workers.
#[test]
fn scripts_have_workers_at_the_same_time() {
    let echo = "(call $answer (local.get $at) (local.get $len))";
    let body = format!(
        "(i32.store (i32.const 0) (i32.const 5))
         (call $post (global.get $worker) (i32.const 0) (i32.const 4))
         (block $none (loop $more
            (call $poll (global.get $worker) (i32.const 16))
            (br_if $none (i32.eqz (i32.load (i32.const 16))))
            (global.set $count (i32.add (global.get $count) (i32.load (i32.load (i32.const 20)))))
            (br $more)))
         (if (i32.gt_u (global.get $count) (i32.const 250))
            (then (i32.store (i32.const {AT}) (i32.const 1))))"
    );
    let wasm = script(ROOM, echo, &body);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let _player = player();
                for _ in 0..5 {
                    assert_eq!(wait(&mut load(&wasm).unwrap()), Ok(1));
                }
            });
        }
    });
}
