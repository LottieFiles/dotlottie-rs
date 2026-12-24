//! What a script costs. See `script/RESULTS.md`.

use std::{
    hint::black_box,
    sync::OnceLock,
    time::{Duration, Instant},
};

use criterion::{
    criterion_group, criterion_main, measurement::WallTime, BatchSize, BenchmarkGroup, BenchmarkId,
    Criterion, Throughput,
};
use dotlottie_rs::{
    dotlottie::build_zip,
    script_bench::{linked, Bridge, Native},
    ColorSpace, Fit, Layout, Player,
};

extern crate self as dotlottie_script;

#[path = "script/guest.rs"]
#[allow(dead_code)]
mod guest;
#[path = "script/native.rs"]
mod native;
pub use native::*;

const SIDE: u32 = 800;
const LOTTIE: &[u8] = include_bytes!("../assets/animations/lottie/test.json");

/// Both guests are built before anything is measured.
fn guest(has_simd: bool) -> &'static [u8] {
    static BUILT: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    &BUILT.get_or_init(|| [false, true].map(guest::build))[usize::from(has_simd)]
}

fn player() -> Player {
    let mut player = Player::new();
    player
        .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
        .unwrap();
    let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
    player
}

/// Times the frames of a scene. It is loaded once for all samples: an engine that
/// compiles does it again, and better, for what has run a while.
fn frames(
    group: &mut BenchmarkGroup<WallTime>,
    id: BenchmarkId,
    wasm: &[u8],
    scene: f32,
    count: u64,
) {
    let mut bridge = None;
    group.bench_function(id, |b| {
        let bridge = bridge.get_or_insert_with(|| Bridge::load(wasm, scene, count as f32).unwrap());
        b.iter(|| bridge.update(black_box(0.01)).unwrap());
    });
}

/// The script and the bridge, with nothing drawn, and the same calls from Rust.
fn bridge(c: &mut Criterion) {
    let _player = player();
    let wasm = guest(true);
    let mut group = c.benchmark_group("bridge");
    frames(
        &mut group,
        BenchmarkId::from_parameter("idle"),
        wasm,
        guest::IDLE,
        1,
    );
    for count in [100, 2_000, 10_000] {
        group.throughput(Throughput::Elements(count));
        for (name, scene) in [
            ("move", guest::MOVE),
            ("sdk", guest::SDK),
            ("transform", guest::TRANSFORM),
            ("still", guest::STILL),
            ("rect", guest::RECT),
            ("path", guest::PATH),
            ("scattered", guest::SCATTERED),
            ("churn", guest::CHURN),
        ] {
            frames(
                &mut group,
                BenchmarkId::new(name, count),
                wasm,
                scene,
                count,
            );
        }
        group.bench_function(BenchmarkId::new("native-move", count), |b| {
            let mut native = Native::new(count as usize, SIDE);
            b.iter(|| native.shift());
        });
    }
    group.finish();
}

/// Each function, or a few that belong together, on every one of 2,000 shapes.
fn call(c: &mut Criterion) {
    const COUNT: u64 = 2_000;

    let _player = player();
    let wasm = guest(true);
    let mut group = c.benchmark_group("call");
    group.throughput(Throughput::Elements(COUNT));
    for (name, scene) in guest::EACH {
        frames(
            &mut group,
            BenchmarkId::from_parameter(name),
            wasm,
            scene,
            COUNT,
        );
    }
    group.finish();
}

/// Frames in which there is input, with nothing drawn, and what reading it takes.
fn input(c: &mut Criterion) {
    const COUNT: u64 = 2_000;

    let _player = player();
    let wasm = guest(true);
    let mut group = c.benchmark_group("input");
    for (name, scene) in [("events", guest::EVENTS), ("held", guest::HELD)] {
        for events in [0, 1, 8, 64] {
            let mut bridge = None;
            group.bench_function(BenchmarkId::new(name, events), |b| {
                let bridge = bridge.get_or_insert_with(|| Bridge::load(wasm, scene, 1.0).unwrap());
                b.iter(|| {
                    bridge.move_pointer(events);
                    bridge.update(black_box(0.01)).unwrap()
                });
            });
        }
    }
    group.throughput(Throughput::Elements(COUNT));
    for (name, scene) in [("event-at", guest::EVENT_AT), ("viewport", guest::VIEWPORT)] {
        let mut bridge = None;
        group.bench_function(BenchmarkId::from_parameter(name), |b| {
            let load = || Bridge::load(wasm, scene, COUNT as f32).unwrap();
            let bridge = bridge.get_or_insert_with(load);
            b.iter(|| {
                bridge.move_pointer(1);
                bridge.update(black_box(0.01)).unwrap()
            });
        });
    }
    group.finish();
}

/// What an app and a script share: a call of a kind, 2,000 times, and frames in which the app
/// sets some, beside those in which the script has as much of its own.
fn inputs(c: &mut Criterion) {
    const COUNT: u64 = 2_000;

    let _player = player();
    let wasm = guest(true);
    let load = |scene, count: u32| Bridge::load_with_inputs(wasm, scene, count as f32).unwrap();
    let mut group = c.benchmark_group("inputs");
    let mut frames = |name: &str, scene, count, set: &dyn Fn(&mut Bridge)| {
        let mut bridge = None;
        group.bench_function(BenchmarkId::from_parameter(name), |b| {
            let bridge = bridge.get_or_insert_with(|| load(scene, count));
            b.iter(|| {
                set(bridge);
                bridge.update(black_box(0.01)).unwrap();
                bridge.poll()
            });
        });
    };
    for (name, scene) in [
        ("get", guest::INPUT_GET),
        ("own", guest::INPUT_OWN),
        ("set", guest::INPUT_SET),
    ] {
        frames(name, scene, COUNT as u32, &|_| {});
    }
    for count in [0, 1, 8, 64, 200] {
        let name = format!("app-sets/{count}");
        frames(&name, guest::IDLE, 1, &|bridge| bridge.set_numbers(count));
    }
    frames("dashboard", guest::DASHBOARD, 200, &|bridge| {
        bridge.set_numbers(200);
    });
    for count in [1_000, 10_000, 100_000] {
        let name = |of| format!("{of}/{count}");
        frames(&name("charts"), guest::CHARTS, count, &|bridge| {
            bridge.set_lists(count);
        });
        frames(&name("charts-own"), guest::CHARTS_OWN, count, &|_| {});
    }
    group.finish();
}

/// What a script's thread does for sound: 2,000 calls of a kind, and frames in which 32 play
/// and nothing is new. What is heard is made on another thread, and is not in this.
fn sound(c: &mut Criterion) {
    const COUNT: u64 = 2_000;

    let _player = player();
    let wasm = guest(true);
    let mut group = c.benchmark_group("sound");
    let id = BenchmarkId::from_parameter;
    frames(&mut group, id("sounding"), wasm, guest::SOUNDING, 32);
    group.throughput(Throughput::Elements(COUNT));
    for (name, scene) in [
        ("play", guest::SOUND_PLAY),
        ("volume", guest::SOUND_VOLUME),
        ("position", guest::SOUND_POSITION),
    ] {
        frames(&mut group, id(name), wasm, scene, COUNT);
    }
    #[cfg(feature = "audio")]
    mixing(&mut group);
    group.finish();
}

/// What the thread of the audio device does, for each frame of its own.
#[cfg(feature = "audio")]
fn mixing(group: &mut BenchmarkGroup<WallTime>) {
    use dotlottie_rs::script_bench::Mixing;

    group.throughput(Throughput::Elements(Mixing::FRAMES as u64));
    for (name, is_stereo) in [("mono", false), ("stereo", true)] {
        for count in [0, 1, 32] {
            let mut mixing = Mixing::new(count, is_stereo);
            group.bench_function(BenchmarkId::new(name, count), |b| {
                b.iter(|| mixing.render())
            });
        }
    }
}

/// Arithmetic alone.
fn math(c: &mut Criterion) {
    let _player = player();
    let mut group = c.benchmark_group("math");
    group.throughput(Throughput::Elements(10_000));
    for (name, has_simd) in [("scalar", false), ("simd", true)] {
        let id = BenchmarkId::from_parameter(name);
        frames(&mut group, id, guest(has_simd), guest::MATH, 10_000);
    }
    group.finish();
}

/// Whole frames, drawn.
fn frame(c: &mut Criterion) {
    let wasm = guest(true);
    let mut group = c.benchmark_group("frame");
    for count in [2_000, 10_000] {
        let mut loaded = None;
        group.bench_function(BenchmarkId::new("script", count), |b| {
            let player = loaded.get_or_insert_with(|| {
                let mut player = player();
                player
                    .load_script_data(wasm, guest::MOVE, count as f32)
                    .unwrap();
                player
            });
            b.iter(|| player.tick(10.0).unwrap());
        });
        group.bench_function(BenchmarkId::new("native", count), |b| {
            let _player = player();
            let mut native = Native::new(count, SIDE);
            b.iter(|| {
                native.shift();
                native.draw();
            });
        });
    }
    group.finish();
}

/// The effects of the SDK: whole frames, the script and the bridge alone, and whole ones
/// of the same source without a script. Of a frame, over all that an effect does before
/// it starts over.
fn effect(c: &mut Criterion) {
    const FRAMES: u32 = 256;
    const DELTA: f32 = 0.0165;

    fn a_frame(times: u64, mut run: impl FnMut()) -> Duration {
        let start = Instant::now();
        for _ in 0..times * u64::from(FRAMES) {
            run();
        }
        start.elapsed() / FRAMES
    }

    let _player = player();
    let mut group = c.benchmark_group("effect");
    group.sample_size(10);
    group.measurement_time(Duration::from_millis(2_500));
    type Native = fn(u32, u32) -> Box<dyn Drawn>;
    let effects: [(&str, Native); 3] = [
        ("fire", fire::native),
        ("explosion", explosion::native),
        ("light", light::native),
    ];
    for (name, native) in effects {
        let built = OnceLock::new();
        let wasm = || built.get_or_init(|| guest::effect(name));
        let mut player = None;
        group.bench_function(BenchmarkId::new(name, "script"), |b| {
            let player = player.get_or_insert_with(|| {
                let mut player = self::player();
                let side = SIDE as f32;
                player.load_script_data(wasm(), side, side).unwrap();
                player
            });
            b.iter_custom(|times| {
                a_frame(times, || {
                    player.tick(DELTA * 1000.0).unwrap();
                })
            });
            assert_eq!(player.script_error(), None);
        });
        let mut bridge = None;
        group.bench_function(BenchmarkId::new(name, "undrawn"), |b| {
            let bridge = bridge
                .get_or_insert_with(|| Bridge::load(wasm(), SIDE as f32, SIDE as f32).unwrap());
            b.iter_custom(|times| {
                a_frame(times, || {
                    bridge.update(DELTA).unwrap();
                })
            });
        });
        let mut drawn = None;
        group.bench_function(BenchmarkId::new(name, "native"), |b| {
            let drawn = drawn.get_or_insert_with(|| native(SIDE, SIDE));
            b.iter_custom(|times| {
                a_frame(times, || {
                    drawn.frame(DELTA);
                })
            });
        });
    }
    group.finish();
}

/// How long a script that does not return holds a frame, with a limit.
fn runaway(c: &mut Criterion) {
    let _player = player();
    dotlottie_rs::set_script_limit(true);
    let wasm = guest(true);
    let mut group = c.benchmark_group("runaway");
    group.sample_size(10);
    for (name, scene) in [("endless", guest::ENDLESS), ("flood", guest::FLOOD)] {
        group.bench_function(name, |b| {
            b.iter_batched(
                || Bridge::load(wasm, scene, 1.0).unwrap(),
                |mut bridge| bridge.update(0.01).unwrap_err(),
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
    dotlottie_rs::set_script_limit(false);
}

fn load(c: &mut Criterion) {
    let _player = player();
    let wasm = guest(true);
    let mut group = c.benchmark_group("load");
    group.bench_function("link", |b| b.iter(|| linked(wasm).unwrap()));
    group.bench_function("all", |b| {
        b.iter(|| Bridge::load(wasm, guest::IDLE, 1.0).unwrap());
    });
    group.finish();
}

/// A .lottie: its animation alone, the script after it from bytes of its own, and both.
fn file(c: &mut Criterion) {
    const SCRIPT: &str = r#"{"version":"2","animations":[{"id":"a"}],"scripts":[{"id":"s","width":8,"height":1}],"initial":{"animation":"a","script":"s"}}"#;
    const PLAIN: &str = r#"{"version":"2","animations":[{"id":"a"}]}"#;

    let wasm = guest(true);
    let packed = |manifest: &str, is_deflated| {
        build_zip(&[
            ("manifest.json", manifest.as_bytes(), is_deflated),
            ("a/a.json", LOTTIE, is_deflated),
            ("w/s.wasm", wasm, is_deflated),
        ])
    };
    let mut group = c.benchmark_group("file");
    for (name, is_deflated) in [("stored", false), ("deflated", true)] {
        let [plain, whole] = [PLAIN, SCRIPT].map(|manifest| packed(manifest, is_deflated));
        let mut player = player();
        group.bench_function(BenchmarkId::new("animation", name), |b| {
            b.iter(|| player.load_dotlottie_data(&plain).unwrap());
        });
        group.bench_function(BenchmarkId::new("parts", name), |b| {
            b.iter(|| {
                player.load_dotlottie_data(&plain).unwrap();
                player.load_script_data(wasm, guest::IDLE, 1.0).unwrap();
            });
        });
        player.unload_script();
        group.bench_function(BenchmarkId::new("whole", name), |b| {
            b.iter(|| player.load_dotlottie_data(&whole).unwrap());
        });
    }
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(300))
        .measurement_time(Duration::from_millis(1000))
        .sample_size(30);
    targets = bridge, call, input, inputs, sound, math, frame, effect, load, file, runaway
}
criterion_main!(benches);
