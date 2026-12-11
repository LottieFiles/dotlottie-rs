use dotlottie_rs::script::{Error, Limits, PointerKind, ScriptEvent};
use dotlottie_rs::{ColorSpace, Player};
use std::ffi::CString;

const SIZE: u32 = 200;

const EMPTY: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[]}"#;

// A 100x100 blue square whose layer opacity goes from 100 to 0.
const FADING_BLUE: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":30,"w":100,"h":100,"layers":[{"ty":4,"ip":0,"op":30,"st":0,"ks":{"o":{"a":1,"k":[{"t":0,"s":[100],"i":{"x":[1],"y":[1]},"o":{"x":[0],"y":[0]}},{"t":29,"s":[0]}]},"p":{"a":0,"k":[50,50]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},{"ty":"fl","c":{"a":0,"k":[0,0,1,1]},"o":{"a":0,"k":100}}]}]}"#;

// Every function a script can import, as the contract other tools build on.
const IMPORTS: &str = r#"
(import "dotlottie" "last_error" (func $last_error (result i32)))
(import "dotlottie" "log" (func $log (param i32 i32)))
(import "dotlottie" "emit" (func $emit (param i32 i32) (result i32)))
(import "dotlottie" "message" (func $message (param i32 i32) (result i32)))
(import "dotlottie" "stage_size" (func $stage_size (param i32) (result i32)))
(import "dotlottie" "canvas_size" (func $canvas_size (param i32) (result i32)))
(import "dotlottie" "viewport" (func $viewport (param i32) (result i32)))
(import "dotlottie" "root" (func $root (result i32)))
(import "dotlottie" "main" (func $main (result i32)))
(import "dotlottie" "group" (func $group (result i32)))
(import "dotlottie" "shape" (func $shape (result i32)))
(import "dotlottie" "animation" (func $animation (param i32 i32) (result i32)))
(import "dotlottie" "destroy" (func $destroy (param i32) (result i32)))
(import "dotlottie" "destroy_tree" (func $destroy_tree (param i32) (result i32)))
(import "dotlottie" "clear" (func $clear (result i32)))
(import "dotlottie" "add" (func $add (param i32 i32) (result i32)))
(import "dotlottie" "insert_below" (func $insert_below (param i32 i32) (result i32)))
(import "dotlottie" "detach" (func $detach (param i32) (result i32)))
(import "dotlottie" "set_transform" (func $set_transform (param i32 f32 f32 f32 f32 f32 f32) (result i32)))
(import "dotlottie" "set_transforms" (func $set_transforms (param i32 i32 i32) (result i32)))
(import "dotlottie" "set_opacity" (func $set_opacity (param i32 f32) (result i32)))
(import "dotlottie" "set_visible" (func $set_visible (param i32 i32) (result i32)))
(import "dotlottie" "set_blend" (func $set_blend (param i32 i32) (result i32)))
(import "dotlottie" "set_clip" (func $set_clip (param i32 i32) (result i32)))
(import "dotlottie" "set_mask" (func $set_mask (param i32 i32 i32) (result i32)))
(import "dotlottie" "path_reset" (func $path_reset (param i32) (result i32)))
(import "dotlottie" "path_append" (func $path_append (param i32 i32 i32 i32 i32) (result i32)))
(import "dotlottie" "path_rect" (func $path_rect (param i32 f32 f32 f32 f32 f32) (result i32)))
(import "dotlottie" "path_ellipse" (func $path_ellipse (param i32 f32 f32 f32 f32) (result i32)))
(import "dotlottie" "set_fill" (func $set_fill (param i32 i32) (result i32)))
(import "dotlottie" "set_fill_gradient" (func $set_fill_gradient (param i32 i32 i32 i32 i32 i32) (result i32)))
(import "dotlottie" "set_fill_rule" (func $set_fill_rule (param i32 i32) (result i32)))
(import "dotlottie" "set_stroke" (func $set_stroke (param i32 f32 i32) (result i32)))
(import "dotlottie" "set_stroke_gradient" (func $set_stroke_gradient (param i32 f32 i32 i32 i32 i32 i32) (result i32)))
(import "dotlottie" "set_stroke_cap" (func $set_stroke_cap (param i32 i32) (result i32)))
(import "dotlottie" "set_stroke_join" (func $set_stroke_join (param i32 i32 f32) (result i32)))
(import "dotlottie" "set_stroke_dash" (func $set_stroke_dash (param i32 i32 i32 f32) (result i32)))
(import "dotlottie" "set_trim" (func $set_trim (param i32 f32 f32) (result i32)))
(import "dotlottie" "text" (func $text (result i32)))
(import "dotlottie" "set_text" (func $set_text (param i32 i32 i32) (result i32)))
(import "dotlottie" "set_font" (func $set_font (param i32 i32 i32) (result i32)))
(import "dotlottie" "set_font_size" (func $set_font_size (param i32 f32) (result i32)))
(import "dotlottie" "set_text_align" (func $set_text_align (param i32 f32 f32) (result i32)))
(import "dotlottie" "set_text_box" (func $set_text_box (param i32 f32 f32 i32) (result i32)))
(import "dotlottie" "set_text_spacing" (func $set_text_spacing (param i32 f32 f32) (result i32)))
(import "dotlottie" "set_text_outline" (func $set_text_outline (param i32 f32 i32) (result i32)))
(import "dotlottie" "set_text_italic" (func $set_text_italic (param i32 f32) (result i32)))
(import "dotlottie" "image" (func $image (param i32 i32) (result i32)))
(import "dotlottie" "image_size" (func $image_size (param i32 i32) (result i32)))
(import "dotlottie" "set_image_size" (func $set_image_size (param i32 f32 f32) (result i32)))
(import "dotlottie" "bounds" (func $bounds (param i32 i32) (result i32)))
(import "dotlottie" "contains" (func $contains (param i32 f32 f32) (result i32)))
(import "dotlottie" "hit" (func $hit (param f32 f32) (result i32)))
(import "dotlottie" "parent" (func $parent (param i32) (result i32)))
(import "dotlottie" "clear_effects" (func $clear_effects (param i32) (result i32)))
(import "dotlottie" "add_blur" (func $add_blur (param i32 f32) (result i32)))
(import "dotlottie" "add_drop_shadow" (func $add_drop_shadow (param i32 i32 f32 f32 f32) (result i32)))
(import "dotlottie" "add_fill_effect" (func $add_fill_effect (param i32 i32) (result i32)))
(import "dotlottie" "add_tint" (func $add_tint (param i32 i32 i32 f32) (result i32)))
(import "dotlottie" "add_tritone" (func $add_tritone (param i32 i32 i32 i32 f32) (result i32)))
(import "dotlottie" "total_frames" (func $total_frames (param i32) (result f32)))
(import "dotlottie" "duration" (func $duration (param i32) (result f32)))
(import "dotlottie" "animation_size" (func $animation_size (param i32 i32) (result i32)))
(import "dotlottie" "play" (func $play (param i32) (result i32)))
(import "dotlottie" "pause" (func $pause (param i32) (result i32)))
(import "dotlottie" "stop" (func $stop (param i32) (result i32)))
(import "dotlottie" "set_frame" (func $set_frame (param i32 f32) (result i32)))
(import "dotlottie" "frame" (func $frame (param i32) (result f32)))
(import "dotlottie" "set_mode" (func $set_mode (param i32 i32) (result i32)))
(import "dotlottie" "set_loop" (func $set_loop (param i32 i32) (result i32)))
(import "dotlottie" "set_loop_count" (func $set_loop_count (param i32 i32) (result i32)))
(import "dotlottie" "set_speed" (func $set_speed (param i32 f32) (result i32)))
(import "dotlottie" "set_segment" (func $set_segment (param i32 f32 f32) (result i32)))
(import "dotlottie" "clear_segment" (func $clear_segment (param i32) (result i32)))
(import "dotlottie" "set_marker" (func $set_marker (param i32 i32 i32) (result i32)))
(import "dotlottie" "is_playing" (func $is_playing (param i32) (result i32)))
(import "dotlottie" "is_complete" (func $is_complete (param i32) (result i32)))
(import "dotlottie" "loops" (func $loops (param i32) (result i32)))
(import "dotlottie" "set_volume" (func $set_volume (param i32 f32) (result i32)))
(import "dotlottie" "set_theme" (func $set_theme (param i32 i32 i32) (result i32)))
(import "dotlottie" "set_slot_color" (func $set_slot_color (param i32 i32 i32 i32) (result i32)))
(import "dotlottie" "set_slot_scalar" (func $set_slot_scalar (param i32 i32 i32 f32) (result i32)))
(import "dotlottie" "set_slot_vector" (func $set_slot_vector (param i32 i32 i32 f32 f32) (result i32)))
(import "dotlottie" "reset_slot" (func $reset_slot (param i32 i32 i32) (result i32)))
(import "dotlottie" "reset_slots" (func $reset_slots (param i32) (result i32)))
(import "dotlottie" "sound" (func $sound (param i32 i32) (result i32)))
(import "dotlottie" "play_sound" (func $play_sound (param i32 f32 f32) (result i32)))
(import "dotlottie" "stop_sound" (func $stop_sound (param i32) (result i32)))
(import "dotlottie" "destroy_sound" (func $destroy_sound (param i32) (result i32)))
(import "dotlottie" "machine_set_number" (func $machine_set_number (param i32 i32 f32) (result i32)))
(import "dotlottie" "machine_set_boolean" (func $machine_set_boolean (param i32 i32 i32) (result i32)))
(import "dotlottie" "machine_set_text" (func $machine_set_text (param i32 i32 i32 i32) (result i32)))
(import "dotlottie" "machine_fire" (func $machine_fire (param i32 i32) (result i32)))
(import "dotlottie" "worker_count" (func $worker_count (result i32)))
(import "dotlottie" "worker_spawn" (func $worker_spawn (result i32)))
(import "dotlottie" "worker_post" (func $worker_post (param i32 i32 i32) (result i32)))
(import "dotlottie" "worker_destroy" (func $worker_destroy (param i32) (result i32)))
(import "dotlottie" "worker_reply" (func $worker_reply (param i32 i32) (result i32)))
"#;

const RED: i32 = 0xFF0000FFu32 as i32;
const GREEN: i32 = 0x00FF00FFu32 as i32;

// A script with one page of memory and a `$rect` helper that puts a filled
// rectangle on the stage.
fn script(body: &str) -> Vec<u8> {
    let source = format!(
        r#"(module {IMPORTS}
        (memory (export "memory") 1)
        (func $rect (param $x f32) (param $y f32) (param $w f32) (param $h f32) (param $color i32) (result i32)
            (local $node i32)
            (local.set $node (call $shape))
            (drop (call $path_rect (local.get $node) (local.get $x) (local.get $y) (local.get $w) (local.get $h) (f32.const 0)))
            (drop (call $set_fill (local.get $node) (local.get $color)))
            (drop (call $add (call $root) (local.get $node)))
            (local.get $node))
        {body})"#
    );
    wat::parse_str(source).expect("valid script source")
}

struct Stage {
    player: Player,
    buffer: Vec<u32>,
}

impl Stage {
    /// A 200x200 canvas over a 100x100 composition: one unit is two pixels.
    fn new() -> Self {
        Self::with(EMPTY)
    }

    fn with(animation: &str) -> Self {
        let mut player = Player::new();
        let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
        player
            .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
            .unwrap();
        player
            .load_animation_data(&CString::new(animation).unwrap())
            .unwrap();
        Self { player, buffer }
    }

    fn run(body: &str) -> Self {
        let mut stage = Self::new();
        stage.player.script_load_data(&script(body)).unwrap();
        stage
    }

    /// The pixel at a composition point, as (r, g, b, a).
    fn pixel(&mut self, x: f32, y: f32) -> (u8, u8, u8, u8) {
        let _ = self.player.render();
        let (px, py) = ((x * 2.0) as u32, (y * 2.0) as u32);
        let p = self.buffer[(py * SIZE + px) as usize];
        (p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8)
    }

    fn events(&mut self) -> Vec<ScriptEvent> {
        std::iter::from_fn(|| self.player.script_poll_event()).collect()
    }
}

const CLEAR: (u8, u8, u8, u8) = (0, 0, 0, 0);
const RED_PX: (u8, u8, u8, u8) = (255, 0, 0, 255);
const GREEN_PX: (u8, u8, u8, u8) = (0, 255, 0, 255);
const BLUE_PX: (u8, u8, u8, u8) = (0, 0, 255, 255);

#[test]
fn a_script_draws_on_the_stage() {
    let mut stage = Stage::run(&format!(
        r#"(func (export "dl_init")
            (drop (call $rect (f32.const 10) (f32.const 10) (f32.const 30) (f32.const 30) (i32.const {RED}))))"#
    ));

    assert_eq!(stage.pixel(20.0, 20.0), RED_PX);
    assert_eq!(stage.pixel(60.0, 60.0), CLEAR);
    assert!(stage.player.script_is_loaded());
    assert_eq!(stage.player.script_error(), None);
}

#[test]
fn update_receives_seconds_and_changes_are_drawn_by_tick() {
    let mut stage = Stage::run(&format!(
        r#"(global $node (mut i32) (i32.const 0))
        (global $time (mut f32) (f32.const 0))
        (func (export "dl_init")
            (global.set $node (call $rect (f32.const 0) (f32.const 0) (f32.const 10) (f32.const 10) (i32.const {RED}))))
        (func (export "dl_update") (param $dt f32)
            (global.set $time (f32.add (global.get $time) (local.get $dt)))
            ;; 40 units a second to the right
            (drop (call $set_transform (global.get $node)
                (f32.const 1) (f32.const 0) (f32.const 0) (f32.const 1)
                (f32.mul (global.get $time) (f32.const 40)) (f32.const 0))))"#
    ));

    assert_eq!(stage.pixel(5.0, 5.0), RED_PX);
    assert!(stage.player.tick(500.0).unwrap(), "a moved node is drawn");
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
    assert_eq!(stage.pixel(25.0, 5.0), RED_PX);
    assert!(stage.player.tick(500.0).unwrap());
    assert_eq!(stage.pixel(45.0, 5.0), RED_PX);
}

#[test]
fn pointers_arrive_in_stage_units() {
    let mut stage = Stage::run(&format!(
        r#"(global $node (mut i32) (i32.const 0))
        (func (export "dl_init")
            (global.set $node (call $rect (f32.const -5) (f32.const -5) (f32.const 10) (f32.const 10) (i32.const {RED}))))
        (func (export "dl_pointer") (param $kind i32) (param $x f32) (param $y f32) (param $id i32)
            (if (i32.eq (local.get $kind) (i32.const 0))
                (then (drop (call $set_transform (global.get $node)
                    (f32.const 1) (f32.const 0) (f32.const 0) (f32.const 1)
                    (local.get $x) (local.get $y))))))"#
    ));

    // Canvas pixel 120, 80 is stage point 60, 40.
    stage
        .player
        .script_pointer(PointerKind::Move, 20.0, 20.0, 0);
    stage
        .player
        .script_pointer(PointerKind::Down, 120.0, 80.0, 0);
    assert_eq!(stage.pixel(60.0, 40.0), RED_PX);
    assert_eq!(stage.pixel(10.0, 10.0), CLEAR);
}

#[test]
fn a_path_is_sent_in_one_call() {
    // A triangle: move 10,10; line 90,10; line 50,90; close.
    let mut stage = Stage::run(&format!(
        r#"(data (i32.const 0) "\01\02\02\00")
        (func (export "dl_init") (local $node i32)
            (f32.store (i32.const 16) (f32.const 10)) (f32.store (i32.const 20) (f32.const 10))
            (f32.store (i32.const 24) (f32.const 90)) (f32.store (i32.const 28) (f32.const 10))
            (f32.store (i32.const 32) (f32.const 50)) (f32.store (i32.const 36) (f32.const 90))
            (local.set $node (call $shape))
            (drop (call $path_append (local.get $node) (i32.const 0) (i32.const 4) (i32.const 16) (i32.const 6)))
            (drop (call $set_fill (local.get $node) (i32.const {GREEN})))
            (drop (call $add (call $root) (local.get $node))))"#
    ));

    assert_eq!(stage.pixel(50.0, 30.0), GREEN_PX);
    assert_eq!(stage.pixel(12.0, 80.0), CLEAR);
}

#[test]
fn a_script_drives_the_main_animation() {
    let mut stage = Stage::with(FADING_BLUE);
    assert_eq!(stage.pixel(50.0, 50.0), BLUE_PX);

    stage
        .player
        .script_load_data(&script(
            r#"(func (export "dl_init")
                (drop (call $set_frame (call $main) (f32.const 29)))
                (if (f32.ne (call $total_frames (call $main)) (f32.const 30)) (then unreachable))
                (if (f32.ne (call $duration (call $main)) (f32.const 1)) (then unreachable)))"#,
        ))
        .unwrap();

    assert_eq!(stage.player.current_frame(), 29.0);
    assert_eq!(stage.pixel(50.0, 50.0), CLEAR);
}

#[test]
fn messages_go_both_ways() {
    let mut stage = Stage::run(
        r#"(data (i32.const 0) "ready")
        (func (export "dl_init")
            (drop (call $emit (i32.const 0) (i32.const 5)))
            (call $log (i32.const 0) (i32.const 3)))
        ;; echoes what the application sent
        (func (export "dl_message") (param $len i32)
            (drop (call $emit (i32.const 64) (call $message (i32.const 64) (i32.const 32)))))"#,
    );

    assert_eq!(
        stage.events(),
        [
            ScriptEvent::Message("ready".into()),
            ScriptEvent::Log("rea".into())
        ]
    );
    stage.player.script_send("score:42");
    assert_eq!(stage.events(), [ScriptEvent::Message("score:42".into())]);
}

#[test]
fn a_runaway_script_is_stopped_and_the_player_keeps_going() {
    let mut stage = Stage::new();
    stage.player.set_script_limits(Limits {
        call_fuel: 100_000,
        ..Limits::default()
    });
    stage
        .player
        .script_load_data(&script(&format!(
            r#"(func (export "dl_init")
                (drop (call $rect (f32.const 0) (f32.const 0) (f32.const 10) (f32.const 10) (i32.const {RED}))))
            (func (export "dl_update") (param f32) (loop $forever (br $forever)))"#
        )))
        .unwrap();

    stage.player.tick(16.0).unwrap();
    assert_eq!(stage.player.script_error(), Some(Error::OutOfFuel));
    assert_eq!(stage.events(), [ScriptEvent::Stopped(Error::OutOfFuel)]);
    // What it drew stays, and later ticks do not call it again.
    stage.player.tick(16.0).unwrap();
    assert_eq!(stage.pixel(5.0, 5.0), RED_PX);
    assert_eq!(stage.events(), []);
}

#[test]
fn loading_work_is_charged_to_the_budget() {
    let mut stage = Stage::new();
    stage.player.set_script_limits(Limits {
        init_fuel: 10_000_000,
        ..Limits::default()
    });
    // Asking for animations forever must run out even though each call is one instruction.
    let result = stage.player.script_load_data(&script(
        r#"(func (export "dl_init")
            (loop $again (drop (call $animation (i32.const 0) (i32.const 1))) (br $again)))"#,
    ));
    assert_eq!(result, Err(Error::OutOfFuel));
}

#[test]
fn many_small_animations_fit_in_a_frame() {
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    let file = std::fs::read("assets/animations/dotlottie/v2/multi_anim_theme.lottie").unwrap();
    player.load_dotlottie_data(&file).unwrap();
    // Thirty instances in one update: an animation costs by its size, so a
    // crowd of small ones stays far from the budget of a call.
    player
        .script_load_data(&script(
            r#"(data (i32.const 0) "rect")
            (func (export "dl_init"))
            (func (export "dl_update") (param f32)
                (local $left i32)
                (local.set $left (i32.const 30))
                (loop $again
                    (drop (call $add (call $root) (call $animation (i32.const 0) (i32.const 4))))
                    (local.set $left (i32.sub (local.get $left) (i32.const 1)))
                    (br_if $again (local.get $left))))"#,
        ))
        .unwrap();

    player.tick(16.0).unwrap();
    assert_eq!(player.script_error(), None);
    let work = player.script_work();
    assert!(
        work > 30 * 20_000 && work < 10_000_000,
        "thirty animations cost {work}"
    );
}

#[test]
fn a_crash_while_loading_leaves_a_clean_stage() {
    let mut stage = Stage::new();
    let result = stage.player.script_load_data(&script(&format!(
        r#"(func (export "dl_init")
            (drop (call $rect (f32.const 0) (f32.const 0) (f32.const 10) (f32.const 10) (i32.const {RED})))
            unreachable)"#
    )));

    assert_eq!(result, Err(Error::Trap));
    assert!(!stage.player.script_is_loaded());
    assert!(stage.player.scene().unwrap().is_empty());
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
}

#[test]
fn modules_that_do_not_fit_are_rejected() {
    let mut stage = Stage::new();
    assert_eq!(
        stage.player.script_load_data(b"not wasm"),
        Err(Error::InvalidModule)
    );
    let unknown = wat::parse_str(r#"(module (import "dotlottie" "teleport" (func)))"#).unwrap();
    assert_eq!(
        stage.player.script_load_data(&unknown),
        Err(Error::UnknownImport)
    );
    let mistyped =
        wat::parse_str(r#"(module (import "dotlottie" "root" (func (param f32))))"#).unwrap();
    assert_eq!(
        stage.player.script_load_data(&mistyped),
        Err(Error::UnknownImport)
    );
    assert_eq!(stage.player.script_load("missing"), Err(Error::NotFound));
}

#[test]
fn memory_is_capped() {
    let mut stage = Stage::new();
    stage.player.set_script_limits(Limits {
        memory: 2 << 16,
        ..Limits::default()
    });
    // Growing past the cap fails inside the script instead of taking host memory.
    stage
        .player
        .script_load_data(&script(
            r#"(func (export "dl_init")
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const 1)) (then unreachable))
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable)))"#,
        ))
        .unwrap();

    let too_big = wat::parse_str(r#"(module (memory (export "memory") 3))"#).unwrap();
    assert!(stage.player.script_load_data(&too_big).is_err());
}

#[test]
fn bad_handles_and_pointers_are_errors_not_crashes() {
    let mut stage = Stage::run(
        r#"(func $expect (param $got i32) (param $want i32)
            (if (i32.ne (local.get $got) (local.get $want)) (then unreachable)))
        (func (export "dl_init") (local $shape i32)
            (local.set $shape (call $shape))
            (call $expect (call $set_fill (i32.const 12345) (i32.const -1)) (i32.const -1))
            (call $expect (call $last_error) (i32.const -1))
            (call $expect (call $last_error) (i32.const 0))
            (call $expect (call $add_blur (local.get $shape) (f32.const 2)) (i32.const -2))
            (call $expect (call $set_opacity (local.get $shape) (f32.const nan)) (i32.const -3))
            (call $expect (call $add (local.get $shape) (call $root)) (i32.const -2))
            (call $expect (call $destroy (call $main)) (i32.const -3))
            ;; memory that is not there
            (call $expect (call $path_append (local.get $shape) (i32.const 65530) (i32.const 100) (i32.const 0) (i32.const 0)) (i32.const -10))
            (call $expect (call $stage_size (i32.const 65533)) (i32.const -10))
            (call $expect (call $animation (i32.const -8) (i32.const 64)) (i32.const -1))
            (call $expect (call $last_error) (i32.const -10))
            ;; an animation the file does not have
            (call $expect (call $animation (i32.const 0) (i32.const 4)) (i32.const -1))
            (call $expect (call $last_error) (i32.const -7))
            (call $expect (call $set_blend (local.get $shape) (i32.const 99)) (i32.const -3)))"#,
    );
    assert_eq!(stage.player.script_error(), None);
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
}

#[test]
fn the_stage_and_the_canvas_are_measured() {
    let mut stage = Stage::run(
        r#"(func $expect (param $got f32) (param $want f32)
            (if (f32.ne (local.get $got) (local.get $want)) (then unreachable)))
        (global $resized (mut i32) (i32.const 0))
        (func $measure
            (drop (call $stage_size (i32.const 0)))
            (call $expect (f32.load (i32.const 0)) (f32.const 100))
            (call $expect (f32.load (i32.const 4)) (f32.const 100))
            (drop (call $canvas_size (i32.const 8)))
            (drop (call $viewport (i32.const 16))))
        (func (export "dl_init")
            (call $measure)
            (call $expect (f32.load (i32.const 8)) (f32.const 200))
            (call $expect (f32.load (i32.const 12)) (f32.const 200))
            (call $expect (f32.load (i32.const 16)) (f32.const 0))
            (call $expect (f32.load (i32.const 24)) (f32.const 100))
            (call $expect (f32.load (i32.const 28)) (f32.const 100)))
        ;; a 400x200 canvas shows the stage centered, 50 more units on each side
        (func (export "dl_resize") (param $w f32) (param $h f32)
            (call $expect (local.get $w) (f32.const 400))
            (call $expect (local.get $h) (f32.const 200))
            (call $measure)
            (call $expect (f32.load (i32.const 16)) (f32.const -50))
            (call $expect (f32.load (i32.const 20)) (f32.const 0))
            (call $expect (f32.load (i32.const 24)) (f32.const 200))
            (call $expect (f32.load (i32.const 28)) (f32.const 100))
            (global.set $resized (i32.const 1)))
        (func (export "dl_update") (param f32)
            (if (global.get $resized) (then (drop (call $emit (i32.const 100) (i32.const 0))))))"#,
    );

    stage.player.tick(16.0).unwrap();
    assert_eq!(stage.events(), []);

    let mut wide = vec![0u32; 400 * 200];
    stage
        .player
        .set_sw_target(&mut wide, 400, 400, 200, ColorSpace::ABGR8888)
        .unwrap();
    stage.player.tick(16.0).unwrap();
    assert_eq!(stage.player.script_error(), None);
    assert_eq!(stage.events(), [ScriptEvent::Message(String::new())]);
}

#[test]
fn unloading_and_loading_another_file_clear_what_the_script_made() {
    let body = format!(
        r#"(func (export "dl_init")
            (drop (call $rect (f32.const 0) (f32.const 0) (f32.const 10) (f32.const 10) (i32.const {RED}))))"#
    );
    let mut stage = Stage::run(&body);
    assert_eq!(stage.pixel(5.0, 5.0), RED_PX);
    stage.player.script_unload();
    assert!(!stage.player.script_is_loaded());
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);

    stage.player.script_load_data(&script(&body)).unwrap();
    assert_eq!(stage.pixel(5.0, 5.0), RED_PX);
    stage
        .player
        .load_animation_data(&CString::new(EMPTY).unwrap())
        .unwrap();
    assert!(!stage.player.script_is_loaded());
    assert_eq!(stage.pixel(5.0, 5.0), CLEAR);
}

#[test]
fn a_script_hit_tests_and_writes_text() {
    let mut stage = Stage::run(&format!(
        r#"(data (i32.const 0) "HIT")
        (global $button (mut i32) (i32.const 0))
        (global $label (mut i32) (i32.const 0))
        (func (export "dl_init")
            (global.set $button (call $rect (f32.const 20) (f32.const 20) (f32.const 40) (f32.const 20) (i32.const {RED})))
            (global.set $label (call $text))
            (drop (call $set_font_size (global.get $label) (f32.const 30)))
            (drop (call $set_fill (global.get $label) (i32.const {GREEN})))
            (drop (call $set_transform (global.get $label)
                (f32.const 1) (f32.const 0) (f32.const 0) (f32.const 1) (f32.const 10) (f32.const 60)))
            (drop (call $add (call $root) (global.get $label)))
            ;; the box of the button
            (if (i32.ne (call $bounds (global.get $button) (i32.const 32)) (i32.const 1)) (then unreachable))
            (if (f32.ne (f32.load (i32.const 32)) (f32.const 20)) (then unreachable))
            (if (f32.ne (f32.load (i32.const 40)) (f32.const 40)) (then unreachable))
            (if (i32.ne (call $parent (global.get $button)) (call $root)) (then unreachable)))
        (func (export "dl_pointer") (param $kind i32) (param $x f32) (param $y f32) (param $id i32)
            (if (i32.eq (call $hit (local.get $x) (local.get $y)) (global.get $button))
                (then (drop (call $set_text (global.get $label) (i32.const 0) (i32.const 3))))))"#
    ));

    let green = |stage: &mut Stage| {
        let _ = stage.player.render();
        stage.buffer.iter().filter(|&&p| p == 0xFF00FF00).count()
    };
    assert_eq!(green(&mut stage), 0);
    stage
        .player
        .script_pointer(PointerKind::Down, 180.0, 180.0, 0);
    assert_eq!(green(&mut stage), 0, "a miss writes nothing");
    stage
        .player
        .script_pointer(PointerKind::Down, 80.0, 60.0, 0);
    assert!(green(&mut stage) > 200, "a hit writes the label");
    assert_eq!(stage.player.script_error(), None);
}

#[test]
fn simd_moves_many_nodes_in_one_call() {
    // Four squares in a row; each update adds 4 lanes of velocity to 4 lanes
    // of x and hands all four transforms over at once.
    let mut stage = Stage::run(&format!(
        r#"(func (export "dl_init") (local $i i32)
            (loop $each
                ;; handles at 0.., transforms (six floats each) at 64..
                (i32.store (i32.mul (local.get $i) (i32.const 4))
                    (call $rect (f32.const 0) (f32.const 0) (f32.const 10) (f32.const 10) (i32.const {RED})))
                (f32.store (i32.add (i32.const 64) (i32.mul (local.get $i) (i32.const 24))) (f32.const 1))
                (f32.store (i32.add (i32.const 76) (i32.mul (local.get $i) (i32.const 24))) (f32.const 1))
                ;; rows 20 units apart
                (f32.store (i32.add (i32.const 84) (i32.mul (local.get $i) (i32.const 24)))
                    (f32.mul (f32.convert_i32_u (local.get $i)) (f32.const 20)))
                (br_if $each (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 4))))
            ;; x positions at 256, velocities 10, 20, 30, 40 units a second at 272
            (v128.store (i32.const 272) (v128.const f32x4 10 20 30 40)))
        (func (export "dl_update") (param $dt f32) (local $i i32)
            (v128.store (i32.const 256)
                (f32x4.add (v128.load (i32.const 256))
                    (f32x4.mul (v128.load (i32.const 272)) (f32x4.splat (local.get $dt)))))
            (loop $each
                (f32.store (i32.add (i32.const 80) (i32.mul (local.get $i) (i32.const 24)))
                    (f32.load (i32.add (i32.const 256) (i32.mul (local.get $i) (i32.const 4)))))
                (br_if $each (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 4))))
            (drop (call $set_transforms (i32.const 0) (i32.const 64) (i32.const 4))))"#
    ));

    stage.player.tick(1000.0).unwrap();
    assert_eq!(stage.player.script_error(), None);
    for (row, x) in [10.0, 20.0, 30.0, 40.0].into_iter().enumerate() {
        let y = row as f32 * 20.0 + 5.0;
        assert_eq!(stage.pixel(x + 5.0, y), RED_PX, "row {row}");
        assert_eq!(stage.pixel(x - 5.0, y), CLEAR, "row {row}");
    }
}

impl Stage {
    // Ticks until the script reports `count` events, for work done on other threads.
    fn wait_for_events(&mut self, count: usize) -> Vec<ScriptEvent> {
        let mut events = Vec::new();
        for _ in 0..500 {
            self.player.tick(16.0).unwrap();
            events.extend(self.events());
            if events.len() >= count {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        events
    }
}

// A worker that answers each job with its bytes in upper case, and a script
// that sends it "abc" and "xyz" and passes the answers on to the application.
const SHOUTING_WORKER: &str = r#"
    (data (i32.const 0) "abcxyz")
    (func (export "dl_work") (param $len i32) (local $i i32)
        (drop (call $message (i32.const 1024) (local.get $len)))
        (loop $each
            (i32.store8 (i32.add (i32.const 1024) (local.get $i))
                (i32.sub (i32.load8_u (i32.add (i32.const 1024) (local.get $i))) (i32.const 32)))
            (br_if $each (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $len))))
        (drop (call $worker_reply (i32.const 1024) (local.get $len)))
        ;; a worker has no scene
        (if (i32.ne (call $shape) (i32.const -1)) (then unreachable)))
    (func (export "dl_worker_message") (param $worker i32) (param $len i32)
        (drop (call $emit (i32.const 2048) (call $message (i32.const 2048) (local.get $len)))))"#;

#[test]
fn workers_run_jobs_on_other_threads() {
    let mut stage = Stage::run(&format!(
        r#"{SHOUTING_WORKER}
        (func (export "dl_init") (local $worker i32)
            (local.set $worker (call $worker_spawn))
            (if (i32.eq (local.get $worker) (i32.const -1)) (then unreachable))
            (if (call $worker_post (local.get $worker) (i32.const 0) (i32.const 3)) (then unreachable))
            (if (call $worker_post (local.get $worker) (i32.const 3) (i32.const 3)) (then unreachable))
            ;; replying is for workers
            (if (i32.ne (call $worker_reply (i32.const 0) (i32.const 1)) (i32.const -2)) (then unreachable))
            (if (i32.ne (call $worker_post (i32.const 7) (i32.const 0) (i32.const 1)) (i32.const -3)) (then unreachable)))"#
    ));

    assert_eq!(
        stage.wait_for_events(2),
        [
            ScriptEvent::Message("ABC".into()),
            ScriptEvent::Message("XYZ".into())
        ],
        "answers arrive in the order the jobs were sent"
    );
    assert_eq!(stage.player.script_error(), None);
}

#[test]
fn workers_are_counted_and_a_runaway_one_is_stopped() {
    let mut stage = Stage::new();
    stage.player.set_script_limits(Limits {
        workers: 2,
        worker_fuel: 100_000,
        ..Limits::default()
    });
    stage
        .player
        .script_load_data(&script(
            r#"(func (export "dl_work") (param i32) (loop $forever (br $forever)))
            (func (export "dl_init") (local $first i32)
                (if (i32.gt_u (call $worker_count) (i32.const 2)) (then unreachable))
                (local.set $first (call $worker_spawn))
                (drop (call $worker_spawn))
                (if (i32.ne (call $worker_spawn) (i32.const -1)) (then unreachable))
                (if (i32.ne (call $last_error) (i32.const -4)) (then unreachable))
                ;; destroying one makes room for another
                (if (call $worker_destroy (local.get $first)) (then unreachable))
                (if (i32.ne (call $worker_spawn) (local.get $first)) (then unreachable))
                (drop (call $worker_post (local.get $first) (i32.const 0) (i32.const 1))))"#,
        ))
        .unwrap();

    let events = stage.wait_for_events(1);
    assert_eq!(
        events,
        [ScriptEvent::Log(
            "worker 0 stopped: the script used up its instruction budget".into()
        )]
    );
    assert_eq!(
        stage.player.script_error(),
        None,
        "the script itself goes on"
    );
}

#[test]
fn keys_reach_the_script() {
    let mut stage = Stage::run(
        r#"(func (export "dl_key") (param $down i32) (param $len i32)
            (if (local.get $down)
                (then (drop (call $emit (i32.const 64) (call $message (i32.const 64) (local.get $len)))))))"#,
    );
    stage.player.script_key(true, "ArrowLeft");
    stage.player.script_key(false, "ArrowLeft");
    stage.player.script_key(true, " ");
    assert_eq!(
        stage.events(),
        [
            ScriptEvent::Message("ArrowLeft".into()),
            ScriptEvent::Message(" ".into())
        ]
    );
}

#[test]
fn the_script_hears_the_main_animation_loop_and_complete() {
    // Emits L for a loop and C for completion, each with the loops so far.
    let mut stage = Stage::run(
        r#"(func (export "dl_animation") (param $node i32) (param $kind i32) (param $loops i32)
            (if (i32.ne (local.get $node) (call $main)) (then unreachable))
            (i32.store8 (i32.const 64) (select (i32.const 67) (i32.const 76) (local.get $kind)))
            (i32.store8 (i32.const 65) (i32.add (i32.const 48) (local.get $loops)))
            (drop (call $emit (i32.const 64) (i32.const 2))))"#,
    );
    stage.player.set_loop(true);
    stage.player.set_loop_count(2);
    stage.player.play().unwrap();
    let mut events = Vec::new();
    for _ in 0..400 {
        stage.player.tick(50.0).unwrap();
        events.extend(stage.events());
    }
    assert_eq!(
        events,
        [
            ScriptEvent::Message("L1".into()),
            ScriptEvent::Message("L2".into()),
            ScriptEvent::Message("C2".into())
        ]
    );

    // Looping without end never completes.
    stage.player.set_loop_count(0);
    stage.player.play().unwrap();
    let mut events = Vec::new();
    for _ in 0..70 {
        stage.player.tick(50.0).unwrap();
        events.extend(stage.events());
    }
    assert_eq!(
        events,
        [
            ScriptEvent::Message("L1".into()),
            ScriptEvent::Message("L2".into()),
            ScriptEvent::Message("L3".into())
        ]
    );
}

#[test]
fn a_script_and_a_state_machine_talk() {
    use dotlottie_rs::OpenUrlPolicy;
    const MACHINE: &str = r#"{
        "initial": "a",
        "states": [
            {"type": "PlaybackState", "name": "a", "animation": "", "transitions": [
                {"type": "Transition", "toState": "b", "guards": [
                    {"type": "Numeric", "conditionType": "Equal", "inputName": "level", "compareTo": 2}]}]},
            {"type": "PlaybackState", "name": "b", "animation": "", "transitions": [],
                "entryActions": [{"type": "FireCustomEvent", "value": "reached_b"}]}],
        "inputs": [{"type": "Numeric", "name": "level", "value": 0}],
        "interactions": []
    }"#;
    // A press sets the machine's input; what the machine reports is passed
    // on, after a digit for its kind.
    let mut stage = Stage::run(
        r#"(data (i32.const 0) "level")
        (func (export "dl_pointer") (param i32 f32 f32 i32)
            (if (call $machine_set_number (i32.const 0) (i32.const 5) (f32.const 2)) (then unreachable)))
        (func (export "dl_machine") (param $kind i32) (param $len i32)
            (i32.store8 (i32.const 63) (i32.add (i32.const 48) (local.get $kind)))
            (drop (call $emit (i32.const 63)
                (i32.add (i32.const 1) (call $message (i32.const 64) (local.get $len))))))"#,
    );
    let mut machine = stage.player.state_machine_load_data(MACHINE).unwrap();
    machine.start(&OpenUrlPolicy::default()).unwrap();
    machine.tick(16.0).unwrap();
    let events = |machine: &mut dotlottie_rs::StateMachineEngine| -> Vec<ScriptEvent> {
        std::iter::from_fn(|| machine.player.script_poll_event()).collect()
    };
    assert_eq!(events(&mut machine), [ScriptEvent::Message("1a".into())]);

    machine
        .player
        .script_pointer(PointerKind::Down, 10.0, 10.0, 0);
    machine.tick(16.0).unwrap();
    assert_eq!(machine.get_current_state_name(), "b");
    machine.tick(16.0).unwrap();
    let heard = events(&mut machine);
    assert!(
        heard.contains(&ScriptEvent::Message("1b".into())),
        "{heard:?}"
    );
    assert!(
        heard.contains(&ScriptEvent::Message("0reached_b".into())),
        "{heard:?}"
    );
    assert_eq!(machine.player.script_error(), None);
}

#[test]
fn a_state_machine_drives_a_node_through_its_script() {
    use dotlottie_rs::OpenUrlPolicy;
    const MACHINE: &str = r#"{
        "initial": "idle",
        "states": [
            {"type": "PlaybackState", "name": "idle", "animation": "", "transitions": [
                {"type": "Transition", "toState": "burst", "guards": [
                    {"type": "Boolean", "conditionType": "Equal", "inputName": "go", "compareTo": true}]}]},
            {"type": "PlaybackState", "name": "burst", "animation": "", "transitions": []}],
        "inputs": [{"type": "Boolean", "name": "go", "value": false}],
        "interactions": []
    }"#;
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    let file = std::fs::read("assets/animations/dotlottie/v2/multi_anim_theme.lottie").unwrap();
    player.load_dotlottie_data(&file).unwrap();
    // The script owns a second animation and plays it when the machine
    // enters "burst". A press reports whether it plays and has moved on.
    player
        .script_load_data(&script(
            r#"(data (i32.const 0) "rect")
            (global $node (mut i32) (i32.const -1))
            (func (export "dl_init")
                (global.set $node (call $animation (i32.const 0) (i32.const 4)))
                (drop (call $add (call $root) (global.get $node))))
            (func (export "dl_machine") (param $kind i32) (param $len i32)
                (drop (call $message (i32.const 64) (local.get $len)))
                (if (i32.and (i32.eq (local.get $kind) (i32.const 1))
                        (i32.eq (i32.load8_u (i32.const 64)) (i32.const 98)))
                    (then (drop (call $play (global.get $node))))))
            (func (export "dl_pointer") (param i32 f32 f32 i32)
                (i32.store8 (i32.const 32) (i32.add (i32.const 48) (call $is_playing (global.get $node))))
                (i32.store8 (i32.const 33) (i32.add (i32.const 48)
                    (f32.gt (call $frame (global.get $node)) (f32.const 0))))
                (drop (call $emit (i32.const 32) (i32.const 2))))"#,
        ))
        .unwrap();

    let mut machine = player.state_machine_load_data(MACHINE).unwrap();
    machine.start(&OpenUrlPolicy::default()).unwrap();
    let report = |machine: &mut dotlottie_rs::StateMachineEngine| {
        machine
            .player
            .script_pointer(PointerKind::Down, 1.0, 1.0, 0);
        std::iter::from_fn(|| machine.player.script_poll_event()).last()
    };
    for _ in 0..5 {
        machine.tick(16.0).unwrap();
    }
    assert_eq!(
        report(&mut machine),
        Some(ScriptEvent::Message("00".into()))
    );

    machine.set_boolean_input("go", true, true, false);
    for _ in 0..5 {
        machine.tick(16.0).unwrap();
    }
    assert_eq!(machine.get_current_state_name(), "burst");
    assert_eq!(
        report(&mut machine),
        Some(ScriptEvent::Message("11".into()))
    );
    assert_eq!(machine.player.script_error(), None);
}

#[test]
fn a_dotlottie_carries_its_script() {
    let mut player = Player::new();
    let mut buffer = vec![0u32; (SIZE * SIZE) as usize];
    player
        .set_sw_target(&mut buffer, SIZE, SIZE, SIZE, ColorSpace::ABGR8888)
        .unwrap();
    player
        .load_dotlottie_data(include_bytes!(concat!(
            env!("DOTLOTTIE_SCRIPTS"),
            "/scripted.lottie"
        )))
        .unwrap();
    assert!(player.script_is_loaded(), "the initial script runs");
    assert_eq!(player.script_error(), None);
    assert_eq!(player.script_load("missing"), Err(Error::NotFound));
    assert!(player.script_is_loaded(), "a wrong id leaves it running");

    let manifest = player.manifest().unwrap();
    let scripts = manifest.scripts.as_ref().unwrap();
    assert_eq!(scripts.len(), 1);
    let initial = manifest.initial.as_ref().unwrap().script.clone().unwrap();
    assert_eq!(initial, scripts[0].id);

    player.script_load(&initial).unwrap();
    assert!(player.script_is_loaded());
    assert_eq!(
        player.script_work(),
        0,
        "nothing is counted before an update"
    );
    for _ in 0..30 {
        player.tick(16.0).unwrap();
    }
    assert_eq!(player.script_error(), None);
    let work = player.script_work();
    assert!(work > 0 && work < 50_000_000, "an update's work is counted");
    let _ = player.render();
    let drawn = buffer.iter().filter(|&&pixel| pixel >> 24 == 255).count();
    assert_eq!(drawn, buffer.len(), "the game paints its whole stage");
}

// Scripts written with the `dotlottie-script` crate, built along with the tests.
mod sdk {
    use super::*;

    #[test]
    fn pulse_follows_the_pointer() {
        let mut stage = Stage::new();
        stage
            .player
            .script_load_data(include_bytes!(concat!(
                env!("DOTLOTTIE_SCRIPTS"),
                "/pulse.wasm"
            )))
            .unwrap();
        assert_eq!(stage.pixel(50.0, 50.0), (255, 90, 40, 255));
        assert_eq!(stage.pixel(80.0, 20.0), CLEAR);

        stage
            .player
            .script_pointer(PointerKind::Move, 160.0, 40.0, 0);
        for _ in 0..120 {
            stage.player.tick(16.0).unwrap();
        }
        assert_eq!(stage.player.script_error(), None);
        assert_eq!(stage.pixel(80.0, 20.0), (255, 90, 40, 255));
        assert_eq!(stage.pixel(50.0, 50.0), CLEAR);
    }

    // Each head grows from a scale of zero; its gradient petals must not
    // come out black.
    #[test]
    fn garden_blooms_in_color() {
        let mut stage = Stage::new();
        stage
            .player
            .script_load_data(include_bytes!(concat!(
                env!("DOTLOTTIE_SCRIPTS"),
                "/garden.wasm"
            )))
            .unwrap();
        for _ in 0..240 {
            stage.player.tick(1000.0 / 60.0).unwrap();
            let _ = stage.player.render();
        }
        assert_eq!(stage.player.script_error(), None);
        let sky = (SIZE * SIZE * 3 / 4) as usize;
        let dark = stage.buffer[..sky]
            .iter()
            .filter(|&&p| p.to_le_bytes()[..3].iter().all(|&c| c < 20))
            .count();
        assert_eq!(dark, 0);
    }
}
