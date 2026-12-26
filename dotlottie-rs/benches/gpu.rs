//! What a shader of a script costs. See `script/GPU.md`.
//!
//!     cargo bench --features script-bench,script-gpu --bench gpu -- [options]
//!
//!     glide.lottie    any files with a script, and nothing else, at 1280 x 720
//!     --frames=60     that are measured, after 30 that are not
//!     --only=many     those whose name starts so
//!     --paced         60 frames a second, as an app has them, and not as many as it can
//!     --bmp=folder    where the last picture of each is put, to look at

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use dotlottie_rs::gpu_bench::Screen;
use dotlottie_rs::{Fit, Layout, Player};

#[path = "script/guest.rs"]
#[allow(dead_code)]
mod guest;

const SHADERS: [(&str, &str); 3] = [
    ("lava", include_str!("script/shaders/lava.wgsl")),
    ("marbles", include_str!("script/shaders/marbles.wgsl")),
    ("boxes", include_str!("script/shaders/boxes.wgsl")),
];
const FADES: &str = "@group(0) @binding(0) var<uniform> u: array<vec4f, 5>;
        @group(0) @binding(1) var t: texture_2d<f32>;
        @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
            return textureLoad(t, vec2i(at.xy), 0) * 0.9 + vec4f(0.05, 0.02, 0.01, 0.1) + u[0] * 0.01;
        }";
/// What calls cost, and not pixels. `draws` is a square that is drawn 200 times, each with numbers
/// of its own, `passes` 60 fills of two surfaces, each of which reads the other, and `turns` 60 of
/// one that reads itself.
const MANY: [(&str, u32, &str, &str); 3] = [
    (
        "many draws",
        200,
        "(call $values (local.get $of) (i32.const 1024) (i32.const 20))
        (call $draw (local.get $a) (global.get $mesh) (local.get $of) (i32.const 1))",
        "@group(0) @binding(0) var<uniform> u: array<vec4f, 5>;
        @vertex fn vertex(@location(0) at: vec2f) -> @builtin(position) vec4f {
            return vec4f(at * 0.05 + u[0].xy, 0.0, 1.0);
        }
        @fragment fn fragment() -> @location(0) vec4f { return vec4f(0.5, 0.2, 0.1, 1.0); }",
    ),
    (
        "many passes",
        60,
        "(call $values (local.get $of) (i32.const 1024) (i32.const 20))
        (call $reads (local.get $of) (i32.const 0) (local.get $b))
        (call $fill (local.get $a) (local.get $of))
        (local.set $n (local.get $a)) (local.set $a (local.get $b)) (local.set $b (local.get $n))",
        FADES,
    ),
    (
        "many turns",
        60,
        "(call $values (local.get $of) (i32.const 1024) (i32.const 20))
        (call $reads (local.get $of) (i32.const 0) (local.get $b))
        (call $fill (local.get $b) (local.get $of))",
        FADES,
    ),
];
const SIZES: [[u32; 2]; 4] = [[512, 512], [1280, 720], [1920, 1080], [2560, 1440]];
const DELTA: f32 = 16.5;

struct Took {
    /// The first frame, in which shaders are compiled, until the GPU is done.
    first: f64,
    /// Milliseconds that the thread of the app was busy or waited.
    tick: f64,
    /// And until the GPU was done too.
    whole: f64,
}

/// A script that does `each` so many times a frame, with `$of` a material, and `$a` and `$b`
/// surfaces, of which the first is shown.
fn many(count: u32, each: &str) -> Vec<u8> {
    let gpu = r#"(import "dotlottie:script/gpu@0.1.0""#;
    let scene = r#"(import "dotlottie:script/scene@0.1.0""#;
    let text = format!(
        r#"(module
        {scene} "[constructor]node" (func $node (param i32) (result i32)))
        {scene} "[method]node.add" (func $add (param i32 i32)))
        {gpu} "[static]shader.load" (func $load (param i32 i32 i32)))
        {gpu} "[constructor]material" (func $material (param i32) (result i32)))
        {gpu} "[method]material.set-values" (func $values (param i32 i32 i32)))
        {gpu} "[method]material.set-surface" (func $reads (param i32 i32 i32)))
        {gpu} "[constructor]surface" (func $surface (param i32 i32 i32) (result i32)))
        {gpu} "[constructor]mesh" (func $mesh (param i32 i32 i32 i32 i32 i32) (result i32)))
        {gpu} "[method]surface.show" (func $show (param i32 i32)))
        {gpu} "[method]surface.fill" (func $fill (param i32 i32)))
        {gpu} "[method]surface.draw" (func $draw (param i32 i32 i32 i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "many.wgsl")
        (data (i32.const 16) "\02")
        (data (i32.const 32) "\00\00\80\bf\00\00\80\bf\00\00\80\3f\00\00\80\bf\00\00\80\3f\00\00\80\3f\00\00\80\bf\00\00\80\3f")
        (data (i32.const 64) "\00\00\00\00\01\00\00\00\02\00\00\00\00\00\00\00\02\00\00\00\03\00\00\00")
        (global $of (mut i32) (i32.const 0)) (global $mesh (mut i32) (i32.const 0))
        (global $a (mut i32) (i32.const 0)) (global $b (mut i32) (i32.const 0))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32) (local $n i32)
            (call $load (i32.const 0) (i32.const 9) (i32.const 512))
            (global.set $of (call $material (i32.load (i32.const 516))))
            (global.set $mesh (call $mesh (i32.const 16) (i32.const 1) (i32.const 32) (i32.const 8) (i32.const 64) (i32.const 6)))
            (global.set $a (call $surface (i32.const 512) (i32.const 512) (i32.const 0)))
            (global.set $b (call $surface (i32.const 512) (i32.const 512) (i32.const 0)))
            (local.set $n (call $node (i32.const 3)))
            (call $show (global.get $a) (local.get $n))
            (call $add (i32.const 1) (local.get $n)))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (local $i i32) (local $n i32) (local $of i32) (local $a i32) (local $b i32)
            (local.set $of (global.get $of))
            (local.set $a (global.get $a)) (local.set $b (global.get $b))
            (loop $next
                (f32.store (i32.const 1024) (f32.sub (f32.div (f32.convert_i32_u
                    (i32.rem_u (i32.mul (local.get $i) (i32.const 37)) (i32.const 100))) (f32.const 50)) (f32.const 1)))
                (f32.store (i32.const 1028) (f32.sub (f32.div (f32.convert_i32_u (local.get $i)) (f32.const 100)) (f32.const 1)))
                {each}
                (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const {count}))))))"#
    );
    wat::parse_str(text).expect("it is a module")
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn measure(player: &mut Player, screen: &Screen, frames: u32, is_paced: bool) -> Took {
    let (mut ticks, mut wholes, mut first) = (Vec::new(), Vec::new(), 0.0);
    for nth in 0..30 + frames {
        let start = Instant::now();
        player.tick(DELTA).expect("it is drawn");
        let tick = start.elapsed();
        screen.wait();
        let whole = start.elapsed();
        assert_eq!(player.script_error(), None);
        if nth == 0 {
            first = whole.as_secs_f64() * 1e3;
        }
        if nth >= 30 {
            ticks.push(tick.as_secs_f64() * 1e3);
            wholes.push(whole.as_secs_f64() * 1e3);
        }
        if is_paced {
            std::thread::sleep(Duration::from_micros(16_667).saturating_sub(whole));
        }
    }

    Took {
        first,
        tick: median(ticks),
        whole: median(wholes),
    }
}

fn bmp([width, height]: [u32; 2], pixels: &[u32]) -> Vec<u8> {
    let size = 54 + 4 * width * height;
    let top_down = height.wrapping_neg();
    let head = [
        size,
        0,
        54,
        40,
        width,
        top_down,
        1 | 32 << 16,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let head = head.iter().flat_map(|word: &u32| word.to_le_bytes());
    let pixels = pixels.iter().flat_map(|pixel| pixel.to_le_bytes());

    b"BM".iter().copied().chain(head).chain(pixels).collect()
}

fn main() {
    let options: Vec<_> = std::env::args().skip(1).collect();
    let is_paced = options.iter().any(|option| option == "--paced");
    let option = |name: &str| options.iter().find_map(|option| option.strip_prefix(name));
    let frames = option("--frames=").map_or(60, |frames| frames.parse().expect("a number"));
    let folder = option("--bmp=").map(PathBuf::from);
    let is_asked = |name: &str| option("--only=").is_none_or(|only| name.starts_with(only));
    let shade = guest::example("shade");
    let pace = if is_paced {
        "60 a second"
    } else {
        "as many as it can"
    };
    println!("Milliseconds a frame, the median of {frames}, {pace}.");
    println!("tick: what the app's thread takes. whole: and until the GPU is done.");
    println!("first: the whole of the first frame, in which shaders are compiled.");
    println!(
        "\n{:24}{:>10}{:>9}{:>9}{:>9}",
        "", "size", "tick", "whole", "first"
    );

    let line = |name: &str, [w, h]: [u32; 2], took: Took| {
        println!(
            "{name:24}{:>10}{:>9.2}{:>9.2}{:>9.1}",
            format!("{w}x{h}"),
            took.tick,
            took.whole,
            took.first
        );
    };
    let shaders = SHADERS.map(|(name, code)| (name, code, shade.clone(), &SIZES[..]));
    let calls = MANY.map(|(name, count, each, code)| (name, code, many(count, each), &SIZES[..1]));
    let files: Vec<_> = options
        .iter()
        .filter(|option| option.ends_with(".lottie"))
        .map(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let file = std::fs::read(path).expect("the file is there");
            (name.trim_end_matches(".lottie"), "", file, &SIZES[1..2])
        })
        .collect();
    let has_files = !files.is_empty();
    let all = shaders.into_iter().chain(calls);
    let all = all.filter(|(name, ..)| !has_files && is_asked(name));
    for (name, code, data, sizes) in all.chain(files) {
        for &size in sizes {
            let [w, h] = size;
            let screen = Screen::new(size).expect("there is a GPU");
            let mut player = Player::new();
            // SAFETY: the player ends first.
            unsafe { screen.show(&mut player) }.expect("it is drawn on");
            let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
            let file = format!("x/{}.wgsl", name.split(' ').next().unwrap_or(name));
            player.set_asset_resolver(move |asked| (asked == file).then(|| code.into()));
            let is_loaded = if has_files {
                player.load_dotlottie_data(&data).is_ok()
            } else {
                player.load_script_data(&data, w as f32, h as f32).is_ok()
            };
            assert!(is_loaded, "{name} starts");
            let took = measure(&mut player, &screen, frames, is_paced);
            while let Some(said) = player.poll_script_log() {
                println!("  {said:?}");
            }
            if let Some(folder) = folder.as_ref().filter(|_| size == SIZES[1]) {
                std::fs::write(
                    folder.join(format!("{name}.bmp")),
                    bmp(size, &screen.pixels()),
                )
                .expect("the folder is there");
            }
            line(name, size, took);
        }
    }
}
