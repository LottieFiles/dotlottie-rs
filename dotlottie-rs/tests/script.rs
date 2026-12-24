use std::{
    alloc::{GlobalAlloc, Layout as Block, System},
    cell::Cell,
    sync::OnceLock,
};

use dotlottie_rs::{
    dotlottie::build_zip, script_bench::Bridge, ColorSpace, Fit, InputEvent, Layout, Player,
    ScriptError,
};

extern crate self as dotlottie_script;

#[path = "../benches/script/guest.rs"]
#[allow(dead_code)]
mod guest;
#[path = "../benches/script/native.rs"]
mod native;
pub use native::*;

const LOTTIE: &str = include_str!("../assets/animations/lottie/test.json");
const FRAME: f32 = 1000.0 / 60.0;

/// Counts the allocations of the thread that asks.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: it is the system's.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, block: Block) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        System.alloc(block)
    }

    unsafe fn dealloc(&self, at: *mut u8, block: Block) {
        System.dealloc(at, block);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Counts what does not go by Rust's allocator too, which is ThorVG's, where
/// the system tells of each.
#[cfg(target_os = "macos")]
mod heap {
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
    use std::sync::{Mutex, PoisonError};

    type Logger = extern "C" fn(kind: u32, usize, usize, usize, usize, u32);

    extern "C" {
        static mut malloc_logger: Option<Logger>;
        fn pthread_self() -> *mut c_void;
        fn pthread_getname_np(thread: *mut c_void, to: *mut c_char, len: usize) -> c_int;
    }

    /// The thread that is counted, and how often it allocated. Not a
    /// `thread_local!`: the first use of one allocates.
    static THREAD: AtomicUsize = AtomicUsize::new(0);
    static COUNT: AtomicU64 = AtomicU64::new(0);
    static IN_USE: Mutex<()> = Mutex::new(());

    extern "C" fn log(kind: u32, _: usize, _: usize, _: usize, _: usize, _: u32) {
        const ALLOCATED: u32 = 2;

        let mut name: [c_char; 64] = [0; 64];
        // SAFETY: it only says which thread this is, and what it is called.
        let (thread, name) = unsafe {
            let thread = pthread_self();
            pthread_getname_np(thread, name.as_mut_ptr(), name.len());
            (thread as usize, CStr::from_ptr(name.as_ptr()))
        };
        if kind & ALLOCATED != 0 && (thread == THREAD.load(Relaxed) || name == c"dotlottie-job") {
            COUNT.fetch_add(1, Relaxed);
        }
    }

    /// How often this thread and those of jobs allocated in `run`.
    pub fn count(run: impl FnOnce()) -> u64 {
        let _in_use = IN_USE.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: as in `log`.
        THREAD.store(unsafe { pthread_self() } as usize, Relaxed);
        COUNT.store(0, Relaxed);
        // SAFETY: the system reads it as it allocates, and the function stays.
        unsafe { malloc_logger = Some(log) };
        run();
        // SAFETY: the same.
        unsafe { malloc_logger = None };
        COUNT.load(Relaxed)
    }
}
#[cfg(not(target_os = "macos"))]
mod heap {
    pub fn count(run: impl FnOnce()) -> u64 {
        let before = super::ALLOCATIONS.get();
        run();
        super::ALLOCATIONS.get() - before
    }
}

fn guest(has_simd: bool) -> &'static [u8] {
    static BUILT: [OnceLock<Vec<u8>>; 2] = [OnceLock::new(), OnceLock::new()];
    BUILT[usize::from(has_simd)].get_or_init(|| guest::build(has_simd))
}

fn player() -> Player {
    let mut player = Player::new();
    player
        .set_sw_target(200, 200, ColorSpace::ABGR8888)
        .unwrap();
    // The stage of a guest is not a size, so it is not fitted.
    let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
    player
}

#[test]
fn a_script_draws_without_an_animation() {
    let mut player = player();
    player
        .load_script_data(guest(false), guest::MOVE, 100.0)
        .unwrap();
    assert!(player.tick(FRAME).unwrap());
    assert!(player.pixels().iter().any(|&pixel| pixel != 0));

    player.unload_script();
    player.tick(FRAME).unwrap();
    assert!(player.pixels().iter().all(|&pixel| pixel == 0));
}

/// Who shows a file draws it once it is loaded, before the first `tick`, and draws it anew
/// on a canvas of another size, also while it stands still.
#[test]
fn a_script_is_drawn_in_its_place_without_an_update() {
    // Places its nodes as it starts, and only asks where they are from then on.
    const PICK: f32 = 46.0;
    let mut player = Player::new();
    let mut resized = |side: u32, is_loaded: bool| {
        player
            .set_sw_target(side, side, ColorSpace::ABGR8888)
            .unwrap();
        if !is_loaded {
            player.load_script_data(guest(false), PICK, 100.0).unwrap();
        }
        player.render().unwrap();
        let drawn = player.pixels().to_vec();
        assert!(drawn.iter().any(|&pixel| pixel != 0));

        // It changes nothing.
        player.tick(0.0).unwrap();
        assert!(
            drawn == player.pixels(),
            "{side}, loaded before: {is_loaded}"
        );
    };
    resized(200, false);
    resized(300, true);
    resized(100, true);
}

/// Both what reads the events and what goes by the SDK, which only follows a pointer that
/// is down.
#[test]
fn a_script_follows_the_pointer() {
    for (scene, is_held) in [(guest::EVENTS, false), (guest::HELD, true)] {
        let mut player = player();
        player.load_script_data(guest(true), scene, 1.0).unwrap();
        let mut at = |kind: u8, x: f32, y: f32| {
            let event = InputEvent {
                kind,
                x,
                y,
                ..InputEvent::default()
            };
            player.script_device_event(&event).unwrap();
            player.tick(FRAME).unwrap();
            assert_eq!(player.script_error(), None);
            let first = player.pixels().iter().position(|&pixel| pixel != 0);
            first.map(|at| (at % 200, at / 200))
        };
        let moved = at(InputEvent::POINTER_MOVE, 30.0, 40.0);
        assert_eq!(moved, Some(if is_held { (0, 0) } else { (30, 40) }));
        assert_eq!(at(InputEvent::POINTER_DOWN, 50.0, 60.0), Some((50, 60)));
        assert_eq!(at(InputEvent::POINTER_MOVE, 70.0, 20.0), Some((70, 20)));
        let up = at(InputEvent::POINTER_UP, 90.0, 10.0);
        assert_eq!(up, Some(if is_held { (70, 20) } else { (90, 10) }));
    }
}

#[test]
fn a_script_runs_over_an_animation_that_is_still() {
    let mut player = player();
    player.load_animation_data(LOTTIE).unwrap();
    player.tick(FRAME).unwrap();
    let before = player.pixels().to_vec();

    player
        .load_script_data(guest(false), guest::MOVE, 100.0)
        .unwrap();
    assert!(player.tick(FRAME).unwrap());
    let first = player.pixels().to_vec();
    assert!(before != first);
    // ThorVG draws a rectangle at whole pixels.
    assert!(player.tick(1000.0).unwrap());
    assert!(first != player.pixels());

    // One that moves nothing has nothing drawn.
    player
        .load_script_data(guest(false), guest::STILL, 100.0)
        .unwrap();
    assert!(player.tick(FRAME).unwrap());
    assert!(!player.tick(FRAME).unwrap());
}

/// That it is of a file allocates its id twice and its path once, and to inflate it, if it
/// is compressed, takes three more. Without that there is no copy of it.
#[test]
fn a_script_of_a_file_is_not_copied() {
    let packed = |manifest: &str, is_deflated| {
        build_zip(&[
            ("manifest.json", manifest.as_bytes(), false),
            ("a/a.json", LOTTIE.as_bytes(), false),
            ("w/s.wasm", guest(false), is_deflated),
        ])
    };
    // They differ in one letter, so that reading them takes the same.
    let manifest = |starts: &str| {
        format!(
            r#"{{"version":"2","animations":[{{"id":"a"}}],"scripts":[{{"id":"s","width":{},
                "height":1}}],"initial":{{"animation":"a","{starts}":"s"}}}}"#,
            guest::IDLE,
        )
    };
    let count = |run: &mut dyn FnMut()| {
        run();
        let before = ALLOCATIONS.get();
        run();
        ALLOCATIONS.get() - before
    };
    let mut player = player();
    let plain = packed(&manifest("scripd"), false);
    let parts = count(&mut || {
        player.load_dotlottie_data(&plain).unwrap();
        player
            .load_script_data(guest(false), guest::IDLE, 1.0)
            .unwrap();
    });
    player.unload_script();
    let [stored, deflated] = [false, true].map(|is_deflated| {
        let whole = packed(&manifest("script"), is_deflated);
        let count = count(&mut || player.load_dotlottie_data(&whole).unwrap());
        assert_eq!(player.script_error(), None);
        count
    });
    assert_eq!((stored - parts, deflated - stored), (3, 3));
}

#[test]
fn a_script_stays_when_another_animation_is_loaded() {
    let mut player = player();
    player
        .load_script_data(guest(false), guest::STILL, 100.0)
        .unwrap();
    for _ in 0..3 {
        player.load_animation_data(LOTTIE).unwrap();
        player.tick(FRAME).unwrap();
        let both = player.pixels().to_vec();

        let mut alone = self::player();
        alone.load_animation_data(LOTTIE).unwrap();
        alone.tick(FRAME).unwrap();
        assert!(alone.pixels() != both);
    }
}

#[test]
fn a_script_that_does_not_return_leaves_the_animation_playing() {
    let mut player = player();
    dotlottie_rs::set_script_limit(true);
    player.set_autoplay(true);
    player.load_animation_data(LOTTIE).unwrap();
    // On its own, and by what it has the player do.
    for scene in [guest::ENDLESS, guest::FLOOD] {
        player.load_script_data(guest(false), scene, 1.0).unwrap();
        player.tick(FRAME).unwrap();
        assert_eq!(player.script_error(), Some(&ScriptError::OutOfFuel));

        let before = player.current_frame();
        player.tick(200.0).unwrap();
        assert!(player.current_frame() != before);
    }
    dotlottie_rs::set_script_limit(false);
}

/// Whatever a script does wrong, it alone is stopped.
#[test]
fn a_script_that_fails_leaves_the_player_whole() {
    let mut player = player();
    player.load_animation_data(LOTTIE).unwrap();
    for scene in [guest::RECURSE, guest::WILD, guest::REFUSED, guest::HOARD] {
        player.load_script_data(guest(false), scene, 1.0).unwrap();
        player.tick(FRAME).unwrap();
        let error = player.script_error();
        let is_right = match error {
            Some(ScriptError::Trap(_)) => [guest::RECURSE, guest::WILD].contains(&scene),
            Some(ScriptError::Refused(_)) => [guest::REFUSED, guest::HOARD].contains(&scene),
            _ => false,
        };
        assert!(is_right, "{scene}: {error:?}");

        player
            .load_script_data(guest(false), guest::MOVE, 100.0)
            .unwrap();
        assert!(player.tick(FRAME).unwrap());
        assert_eq!(player.script_error(), None);
    }
}

#[test]
fn a_script_may_grow_its_memory() {
    let mut player = player();
    player
        .load_script_data(guest(false), guest::GROW, 1.0)
        .unwrap();
    for frame in 1..=8 {
        player.tick(FRAME).unwrap();
        let drawn = player.pixels().iter().filter(|&&pixel| pixel != 0).count();
        assert_eq!(drawn, 100 * frame * frame);
    }
}

#[test]
fn scalar_and_simd_draw_the_same() {
    let drawn = [false, true].map(|has_simd| {
        let mut player = player();
        player
            .load_script_data(guest(has_simd), guest::PARTICLES, 200.0)
            .unwrap();
        for _ in 0..30 {
            player.tick(FRAME).unwrap();
        }
        player.pixels().to_vec()
    });
    assert!(drawn[0].iter().any(|&pixel| pixel != 0));
    assert!(drawn[0] == drawn[1]);
}

/// What a script asks for is the same on every engine: `benches/script/web/`
/// holds browsers to the same number.
#[test]
fn every_engine_is_asked_the_same() {
    let _player = player();
    for has_simd in [false, true] {
        for (scene, hash) in [
            (guest::PARTICLES, guest::PARTICLES_HASH),
            (guest::EVERY, guest::EVERY_HASH),
        ] {
            let mut bridge = Bridge::load(guest(has_simd), scene, 200.0).unwrap();
            assert_eq!(bridge.hash(30, 0.016), Ok(hash));
        }
    }
}

/// An app may load a script on one thread and run it on another, and run several
/// at once.
#[test]
fn scripts_run_on_any_thread() {
    struct Sent(Bridge);
    // SAFETY: one thread at a time has it.
    unsafe impl Send for Sent {}

    let _player = player();
    let wasm = guest(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let mut loaded = Sent(Bridge::load(wasm, guest::PARTICLES, 200.0).unwrap());
            scope.spawn(move || {
                let loaded = &mut loaded;
                assert_eq!(loaded.0.hash(30, 0.016), Ok(guest::PARTICLES_HASH));
                let mut own = Bridge::load(wasm, guest::PARTICLES, 200.0).unwrap();
                assert_eq!(own.hash(30, 0.016), Ok(guest::PARTICLES_HASH));
            });
        }
    });
}

/// Counts that do not depend on the machine: `(calls out of the script, bytes
/// on its tapes, allocations)` of a frame of a scene that is running. `churn`
/// also lets go of the root, which is 8 bytes. A shape that is made is ThorVG's
/// to allocate, with its path and a place in its parent.
#[test]
fn a_frame_costs_what_it_did() {
    let _player = player();
    let by_thorvg = |count: u64| if cfg!(target_os = "macos") { count } else { 0 };
    // Of each scene: how often the player is asked for an answer, the bytes each shape
    // has on the tape (of a call, 4 and 4 for each number), and how often ThorVG allocates
    // for it, which only macOS tells.
    let line = 16;
    let each: [(u32, u32, u64); guest::EACH.len()] = [
        (0, 8 + line + 6 * line + 8, 0),
        (0, 8 + line + 4 * 32 + 8, 0),
        (0, 8 + 24, 0),
        (0, 16, 0),
        (0, 20, 0),
        (0, 12, 0),
        (0, 12, 0),
        (0, 16 + 8, 0),
        (0, 20, 0),
        (0, 16 + 12 + 12 + 12, 0),
        (0, 12, 0),
        (0, 16, 0),
        (0, 24 + (16 + 12 + 12) + 12 + 8, 0),
        (0, 32 + 12, 0),
        (0, 32 + (16 + 12 + 12) + 12 + 8, 0),
        (0, 20 + (16 + 12 + 12) + 12 + 8, 0),
        (0, 12, 0),
        (0, 16, 0),
        (0, 16, 0),
        (0, 12, 0),
        (0, 12, 0),
        (0, 12, 0),
        (500, 12 + 16, 0),
        (500, 16 + 12, 0),
        (0, 16, 1),
        (0, 16, 0),
        (0, 20, 1),
        (0, 12 + 12 + 8 + 8, 4),
        (1, 0, 0),
        // Effects, each after a `clear`.
        (0, 8 + 12, 3),
        (0, 8 + 16, 3),
        (0, 8 + 24, 3),
        (0, 8 + 12, 3),
        (0, 8 + 20, 3),
        (0, 8 + 24, 3),
        (0, 8 + 12 + 24, 0),
        // Texts, of which one has eight bytes.
        (0, 20, 1),
        (0, 16, 1),
        (0, 12, 0),
        (0, 12, 2),
        (0, 16, 0),
        (0, 12, 0),
        (0, 16, 0),
        (0, 16, 0),
        (0, 20, 0),
        (500, 20 + 8 + 16, 2),
        (500, 20 + 12 + 16, 2),
        // Pictures.
        (500, 16, 2),
        (0, 20 + 256, 3),
        (0, 16, 0),
        (500, 12 + 16, 0),
        (0, 12, 0),
        // Animations.
        (500, 20, 34),
        (0, 8 + 8, 0),
        (500, 8 + 16, 0),
        (0, 12, 5),
        (0, 12, 0),
        (0, 12, 0),
        (0, 16, 0),
        (500, 8 + 12, 0),
        (0, 0, 5),
    ];
    let each = guest::EACH
        .iter()
        .zip(each)
        .map(|(&(name, scene), (asked, bytes, allocations))| {
            // `pick` is asked for all of them, and then one is moved.
            let bytes = if name == "pick" { 12 + 16 } else { 500 * bytes };
            (
                scene,
                name,
                500,
                (1 + asked, bytes, by_thorvg(500 * allocations)),
            )
        });
    let scenes = [
        (guest::IDLE, "idle", 1, (1, 0, 0)),
        (guest::MOVE, "move", 2000, (1, 2000 * 16, 0)),
        (guest::SDK, "sdk", 2000, (1, 2000 * 16, 0)),
        (guest::TRANSFORM, "transform", 2000, (1, 2000 * 32, 0)),
        (guest::STILL, "still", 2000, (1, 2000 * 16, 0)),
        (guest::RECT, "rect", 1000, (1, 1000 * (8 + 28 + 12), 0)),
        (guest::PATH, "path", 1000, (1, 1000 * (16 + 8 + 56), 0)),
        (guest::PARTICLES, "particles", 2000, (1, 2000 * 16, 0)),
        (guest::EVENTS, "events", 1, (1, 16, 0)),
        (guest::HELD, "held", 1, (1, 0, 0)),
        (guest::EVENT_AT, "event-at", 500, (1, 0, 0)),
        (guest::VIEWPORT, "viewport", 500, (1, 0, 0)),
        (guest::SOUND_PLAY, "sound-play", 500, (1, 500 * (16 + 8), 0)),
        (guest::SOUND_VOLUME, "sound-volume", 500, (1, 500 * 16, 0)),
        (
            guest::SOUND_POSITION,
            "sound-position",
            500,
            (501, 500 * 12, 0),
        ),
        (guest::SOUNDING, "sounding", 32, (1, 0, 0)),
        (
            guest::CHURN,
            "churn",
            100,
            (
                1,
                100 * (12 + 28 + 12 + 16 + 12 + 8 + 8) + 8,
                by_thorvg(400),
            ),
        ),
    ];
    let mut wrong = Vec::new();
    for (scene, name, count, expected) in scenes.into_iter().chain(each) {
        let mut bridge = Bridge::load(guest(true), scene, count as f32).unwrap();
        for _ in 0..30 {
            bridge.move_pointer(400);
            bridge.update(0.01).unwrap();
        }
        bridge.take_counts();
        #[cfg(script_wamr)]
        dotlottie_rs::script_bench::engine_allocations();
        // More than are kept, so some are added up. Only what asks for input has any.
        let allocations = heap::count(|| {
            bridge.move_pointer(400);
            bridge.update(0.01).unwrap();
        });
        #[cfg(script_wamr)]
        let allocations = allocations + u64::from(dotlottie_rs::script_bench::engine_allocations());
        let counts = bridge.take_counts();
        let counted = (counts.tapes, counts.bytes, allocations);
        if counted != expected {
            wrong.push(format!("{name}: {counted:?}, not {expected:?}"));
        }
    }
    // With what the app sets before a frame, and hears of after it. A text or a list that the
    // script asks for is copied into memory that it makes room for itself.
    let lists = Bridge::LISTS;
    for (scene, name, count, set, expected) in [
        (guest::IDLE, "app-sets", 1, [200, 1_000], (1, 0, 0)),
        (guest::INPUT_GET, "input-get", 500, [200, 0], (1, 0, 0)),
        (guest::INPUT_SET, "input-set", 500, [0, 0], (1, 500 * 12, 0)),
        (
            guest::DASHBOARD,
            "dashboard",
            200,
            [200, 0],
            (1, 200 * 16, 0),
        ),
        (
            guest::CHARTS,
            "charts",
            1_000,
            [0, 1_000],
            // For each list one more to copy it: 100 points, of 9 bytes each.
            (1 + lists, lists * (20 + 16 + 900), 0),
        ),
    ] {
        let mut bridge = Bridge::load_with_inputs(guest(true), scene, count as f32).unwrap();
        let frame = |bridge: &mut Bridge| {
            bridge.set_numbers(set[0]);
            if set[1] > 0 {
                bridge.set_lists(set[1]);
            }
            bridge.update(0.01).unwrap();
            bridge.poll();
        };
        for _ in 0..30 {
            frame(&mut bridge);
        }
        bridge.take_counts();
        #[cfg(script_wamr)]
        dotlottie_rs::script_bench::engine_allocations();
        let allocations = heap::count(|| frame(&mut bridge));
        #[cfg(script_wamr)]
        let allocations = allocations + u64::from(dotlottie_rs::script_bench::engine_allocations());
        let counts = bridge.take_counts();
        let counted = (counts.tapes, counts.bytes, allocations);
        if counted != expected {
            wrong.push(format!("{name}: {counted:?}, not {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Work on all threads: no thread allocates for it once it runs, and the picture is the
/// one a single thread makes.
#[test]
fn jobs_cost_no_allocation_and_draw_the_same() {
    let wasm = guest::effect("lava");
    let drawn = [1, 2, 8].map(|lanes| {
        dotlottie_rs::set_script_threads(lanes);
        let mut player = player();
        player.load_script_data(&wasm, 200.0, 200.0).unwrap();
        for _ in 0..30 {
            player.tick(FRAME).unwrap();
        }
        assert_eq!(player.script_error(), None);
        let mut bridge = Bridge::load(&wasm, 200.0, 200.0).unwrap();
        for _ in 0..30 {
            bridge.update(0.01).unwrap();
        }
        bridge.take_counts();
        #[cfg(script_wamr)]
        dotlottie_rs::script_bench::engine_allocations();
        let allocations = heap::count(|| {
            bridge.update(0.01).unwrap();
        });
        #[cfg(script_wamr)]
        let allocations = allocations + u64::from(dotlottie_rs::script_bench::engine_allocations());
        // For the jobs, and for the picture.
        assert_eq!(bridge.take_counts().tapes, 3, "{lanes} threads");
        // ThorVG's, for the pixels: as many as `a_frame_costs_what_it_did` has for them.
        let for_pixels = if cfg!(target_os = "macos") { 3 } else { 0 };
        assert_eq!(allocations, for_pixels, "{lanes} threads");

        player.pixels().to_vec()
    });
    assert!(drawn[0].iter().any(|&pixel| pixel != drawn[0][0]));
    assert!(drawn[0] == drawn[1] && drawn[0] == drawn[2]);
}

/// Each effect of the SDK draws what the same source draws straight on ThorVG.
#[test]
fn an_effect_is_as_it_is_without_a_script() {
    fn compare(name: &str, native: fn(u32, u32) -> Box<dyn Drawn>) {
        const WIDE: u32 = 320;
        const HIGH: u32 = 240;

        let mut player = Player::new();
        player
            .set_sw_target(WIDE, HIGH, ColorSpace::ABGR8888)
            .unwrap();
        player
            .load_script_data(&guest::effect(name), WIDE as f32, HIGH as f32)
            .unwrap();
        let mut native = native(WIDE, HIGH);
        for frame in 0..90 {
            player.tick(32.0).unwrap();
            assert_eq!(player.script_error(), None, "{name}");
            let without = native.frame(0.032);
            // The sine of a script is that of Rust's library, and that of the system is
            // another in its last bit, so an edge can be a little off.
            let off = |(a, b): (&u32, &u32)| {
                let [a, b] = [a, b].map(|pixel| pixel.to_le_bytes());
                a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max()
            };
            let pixels = player.pixels();
            let most = pixels.iter().zip(without).filter_map(off).max().unwrap();
            let count = pixels.iter().zip(without).filter(|(a, b)| a != b).count();
            assert!(most <= 8, "{name}, frame {frame}: {count} by up to {most}");
            assert!(pixels.iter().any(|&pixel| pixel != pixels[0]), "{name}");
        }
    }

    compare("fire", fire::native);
    compare("explosion", explosion::native);
    compare("light", light::native);
}

/// The `.wit` is not of one language: a script in C runs too.
#[test]
fn a_script_in_c_draws() {
    let source = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../dotlottie-script/c/examples/snow.c"
    );
    let wasm = std::env::temp_dir().join(format!("snow-{}.wasm", std::process::id()));
    // Apple's makes no WebAssembly.
    let compilers = ["/opt/homebrew/opt/llvm/bin/clang", "clang"];
    let is_built = std::env::var("WASM_CC")
        .iter()
        .map(String::as_str)
        .chain(compilers)
        .any(|compiler| {
            std::process::Command::new(compiler)
                .args(["--target=wasm32", "-O3", "-Wall", "-Werror", "-nostdlib"])
                .args(["-mbulk-memory", "-Wl,--no-entry", "-o"])
                .args([wasm.as_os_str(), source.as_ref()])
                .output()
                .is_ok_and(|built| built.status.success())
        });
    if !is_built {
        eprintln!("not checked: no clang here makes WebAssembly");
        return;
    }
    let script = std::fs::read(&wasm).unwrap();
    std::fs::remove_file(&wasm).unwrap();

    let mut player = player();
    player.load_script_data(&script, 200.0, 200.0).unwrap();
    let mut before = Vec::new();
    for _ in 0..5 {
        assert!(player.tick(FRAME).unwrap());
        assert_eq!(player.script_error(), None);
        assert!(player.pixels() != before);
        before = player.pixels().to_vec();
    }
}
