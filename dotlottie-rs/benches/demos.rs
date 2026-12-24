//! What the examples of `dotlottie-script/rust/examples` cost as scripts, against the same
//! source without one: compiled for the machine, and straight on ThorVG. See
//! `script/RESULTS.md`.
//!
//!     cargo bench --features script-bench --bench demos -- [marbles ink] [options]
//!
//!     --threads=1     for the jobs of both; as many as a script has without it
//!     --frames=120    that are measured, after as many that are not
//!     --bmp=folder    where the last picture of each is put, to look at
//!
//! Each demo does less where it does not get done in time. A key keeps it from that: then it
//! does the same on every machine, which is what is measured here. A frame of the script is
//! followed by the same one without, so that whatever else the machine does slows down both.

#![allow(clippy::print_stdout)]

extern crate self as dotlottie_script;

use std::{path::PathBuf, sync::atomic::Ordering, time::Instant};

use dotlottie_rs::{
    script_bench::Bridge, set_script_threads, ColorSpace, Fit, InputEvent, Layout, Player,
    ScriptError,
};

#[path = "script/guest.rs"]
#[allow(dead_code)]
mod guest;
#[path = "script/native.rs"]
mod native;
pub use native::*;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
/// A little less than a frame, so that no demo finds that it is late.
const DELTA: f32 = 0.0165;

/// The keys 1, 2 and 3, by their numbers on the USB keyboard page.
const KEYS: [u32; 3] = [30, 31, 32];

struct Demo {
    name: &'static str,
    native: fn(u32, u32) -> Box<dyn Drawn>,
    /// How many frames it takes until there is something to press a key for.
    starts: u32,
    /// What it computes with each of [`KEYS`], or only what it draws.
    sizes: &'static [&'static str],
}

const SIZES: [&str; 3] = ["640 x 360", "960 x 540", "1280 x 720"];

const DEMOS: [Demo; 7] = [
    Demo {
        name: "marbles",
        native: marbles::native,
        starts: 0,
        sizes: &SIZES,
    },
    Demo {
        name: "ink",
        native: ink::native,
        starts: 0,
        sizes: &["480 x 270", SIZES[1], SIZES[2]],
    },
    Demo {
        name: "particles",
        native: particles::native,
        starts: 0,
        sizes: &["262,144", "1,048,576", "2,097,152"],
    },
    Demo {
        name: "glide",
        native: glide::native,
        starts: 186,
        sizes: &SIZES,
    },
    // What these draw is shapes, and they compute little.
    Demo {
        name: "fire",
        native: fire::native,
        starts: 0,
        sizes: &["shapes"],
    },
    Demo {
        name: "explosion",
        native: explosion::native,
        starts: 0,
        sizes: &["shapes"],
    },
    Demo {
        name: "light",
        native: light::native,
        starts: 0,
        sizes: &["shapes"],
    },
];

/// Milliseconds: the median.
fn median(times: impl Iterator<Item = f64>) -> f64 {
    let mut times: Vec<_> = times.collect();
    times.sort_by(f64::total_cmp);

    times[times.len() / 2] * 1e3
}

fn timed(run: impl FnOnce()) -> f64 {
    let start = Instant::now();
    run();
    start.elapsed().as_secs_f64()
}

/// Seconds that the parts of one frame took.
#[derive(Clone, Copy, Default)]
struct Frame {
    /// The script in a player.
    script: f64,
    /// And with nothing drawn, and of that what the player did for it.
    alone: f64,
    player: f64,
    /// Without a script: what computes it, and what draws it.
    native: f64,
    draw: f64,
}

struct Ran {
    frames: Vec<Frame>,
    /// What the dearest frame spends, and the bytes on the tape of the last.
    spent: u32,
    bytes: u32,
    /// The last picture of each.
    pictures: [Vec<u32>; 2],
}

fn run(wasm: &[u8], demo: &Demo, key: Option<u32>, frames: u32) -> Result<Ran, ScriptError> {
    let mut player = Player::new();
    player
        .set_sw_target(WIDTH, HEIGHT, ColorSpace::ABGR8888)
        .expect("there is a target");
    let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
    player.load_script_data(wasm, WIDTH as f32, HEIGHT as f32)?;
    let mut bridge = Bridge::load(wasm, WIDTH as f32, HEIGHT as f32)?;
    let mut native = (demo.native)(WIDTH, HEIGHT);
    let mut ran = Ran {
        frames: Vec::new(),
        spent: 0,
        bytes: 0,
        pictures: Default::default(),
    };

    for nth in 0..demo.starts + 2 * frames {
        if let Some(code) = key.filter(|_| nth == demo.starts) {
            let event = InputEvent {
                kind: InputEvent::KEY_DOWN,
                code,
                ..InputEvent::default()
            };
            player.script_device_event(&event).expect("it is an event");
            bridge.push(&event);
            native.press(code);
        }
        let mut updated = Ok(false);
        let frame = Frame {
            native: timed(|| native.update(DELTA)),
            draw: timed(|| {
                native.draw();
            }),
            alone: timed(|| updated = bridge.update(DELTA)),
            player: bridge.take_took(),
            script: timed(|| {
                player.tick(DELTA * 1e3).expect("the demo is drawn");
            }),
        };
        updated?;
        assert_eq!(player.script_error(), None);
        let counts = bridge.take_counts();
        if nth >= demo.starts + frames {
            ran.frames.push(frame);
            ran.spent = ran.spent.max(bridge.spent());
            ran.bytes = counts.bytes;
        }
    }
    ran.pictures = [player.pixels().to_vec(), native.draw().to_vec()];

    Ok(ran)
}

/// How many pixels of a hundred are seen to differ. Sines and cosines are not the same to
/// the last bit, which some demos make more of with time.
fn differ(pictures: &[Vec<u32>; 2]) -> f64 {
    let [one, other] = pictures;
    let far = |(one, other): (&u32, &u32)| {
        let bytes = one.to_le_bytes().into_iter().zip(other.to_le_bytes());

        bytes
            .into_iter()
            .any(|(one, other)| one.abs_diff(other) > 8)
    };

    100.0 * one.iter().zip(other).filter(|&pair| far(pair)).count() as f64 / one.len() as f64
}

/// A file of the pixels that anything opens.
fn bmp(pixels: &[u32]) -> Vec<u8> {
    let head: [u32; 13] = [
        54 + 4 * WIDTH * HEIGHT,
        0,
        54,
        40,
        WIDTH,
        // From the top down.
        HEIGHT.wrapping_neg(),
        1 | 32 << 16,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let head = head.iter().flat_map(|word| word.to_le_bytes());
    // They are blue first there.
    let pixels = pixels.iter().flat_map(|pixel| {
        let [r, g, b, a] = pixel.to_le_bytes();

        [b, g, r, a]
    });

    b"BM".iter().copied().chain(head).chain(pixels).collect()
}

fn main() {
    let (options, named): (Vec<_>, Vec<_>) = std::env::args()
        .skip(1)
        // Cargo's own.
        .filter(|name| name != "--bench")
        .partition(|name| name.starts_with("--"));
    let option = |name: &str| {
        let of = |option: &String| Some(option.strip_prefix(name)?.strip_prefix('=')?.to_owned());

        options.iter().find_map(of)
    };
    let number = |name| option(name).map(|number| number.parse::<u32>().expect("a number"));
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
    let threads = number("--threads").unwrap_or(cores.min(8));
    set_script_threads(threads);
    jobs::THREADS.store(threads, Ordering::Relaxed);
    let frames = number("--frames").unwrap_or(120);
    let folder = option("--bmp").map(PathBuf::from);

    // ThorVG is initialized while there is one.
    let _player = Player::new();
    println!("Milliseconds a frame, the median of {frames}, on {threads} threads.");
    println!("whole:   the script in a player, and the same without a script on ThorVG");
    println!("compute: of that the script's own, and the same compiled for the machine");
    println!("calls:   what the player did for the script, but for drawing");
    println!("draw:    ThorVG, in the player and without it\n");
    println!(
        "{:22}{:>8}{:>8}{:>7} |{:>8}{:>8} |{:>7} |{:>7}{:>7} |{:>9}{:>8}{:>7}",
        "",
        "whole",
        "native",
        "",
        "compute",
        "native",
        "calls",
        "draw",
        "native",
        "tape KB",
        "spent M",
        "differ"
    );
    for demo in &DEMOS {
        let name = demo.name;
        if !named.is_empty() && !named.iter().any(|named| named == name) {
            continue;
        }
        let wasm = guest::effect(name);
        for (nth, size) in demo.sizes.iter().enumerate() {
            let key = (demo.sizes.len() > 1).then(|| KEYS[nth]);
            let ran = match run(&wasm, demo, key, frames) {
                Ok(ran) => ran,
                Err(why) => {
                    println!("{name:10}{size:>12}  {why}");
                    continue;
                }
            };
            let of = |part: fn(&Frame) -> f64| median(ran.frames.iter().map(part));
            let [script, native] = [of(|it| it.script), of(|it| it.native + it.draw)];
            println!(
                "{name:10}{size:>12}{script:8.2}{native:8.2}{:6.2}x |{:8.2}{:8.2} |{:7.2} |{:7.2}{:7.2} |{:9.1}{:8.1}{:6.1}%",
                script / native,
                of(|it| it.alone - it.player),
                of(|it| it.native),
                of(|it| it.player),
                of(|it| it.script - it.alone),
                of(|it| it.draw),
                f64::from(ran.bytes) / 1024.0,
                f64::from(ran.spent) / 1e6,
                differ(&ran.pictures),
            );
            if let Some(folder) = &folder {
                for (picture, of) in ran.pictures.iter().zip(["script", "native"]) {
                    let file = folder.join(format!("{name}-{}-{of}.bmp", nth + 1));
                    std::fs::write(file, bmp(picture)).expect("the folder is there");
                }
            }
        }
    }
}
