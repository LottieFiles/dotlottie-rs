//! What the large examples of `dotlottie-script/rust/examples` cost, whole frames as an app
//! has them. See `script/RESULTS.md`.
//!
//!     cargo bench --features script-bench --bench demos -- [marbles ink] [options]
//!
//!     --threads=1     for the jobs of a script; as many as there are cores without it
//!     --frames=120    that are measured, after as many that are not
//!     --bmp=folder    where the last picture of each is put, to look at
//!
//! Each demo does less where it does not get done in time. A key keeps it from that: then it
//! does the same on every machine, which is what is measured here.

#![allow(clippy::print_stdout)]

use std::{path::PathBuf, time::Instant};

use dotlottie_rs::{
    script_bench::Bridge, set_script_threads, ColorSpace, Fit, InputEvent, Layout, Player,
    ScriptError,
};

#[path = "script/guest.rs"]
#[allow(dead_code)]
mod guest;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
/// A little less than a frame, so that no demo finds that it is late.
const DELTA: f32 = 0.0165;

/// The keys 1, 2 and 3, by their numbers on the USB keyboard page.
const KEYS: [u32; 3] = [30, 31, 32];

struct Demo {
    name: &'static str,
    /// How many frames it takes until there is something to press a key for.
    starts: u32,
    /// What it computes with each of [`KEYS`].
    sizes: [&'static str; 3],
}

const DEMOS: [Demo; 4] = [
    Demo {
        name: "marbles",
        starts: 0,
        sizes: ["640 x 360", "960 x 540", "1280 x 720"],
    },
    Demo {
        name: "ink",
        starts: 0,
        sizes: ["480 x 270", "960 x 540", "1280 x 720"],
    },
    Demo {
        name: "particles",
        starts: 0,
        sizes: ["262,144", "1,048,576", "2,097,152"],
    },
    Demo {
        name: "glide",
        starts: 186,
        sizes: ["640 x 360", "960 x 540", "1280 x 720"],
    },
];

/// The median and what one in twenty is over, in milliseconds.
fn spread(mut times: Vec<f64>) -> [f64; 2] {
    times.sort_by(f64::total_cmp);

    [times.len() / 2, times.len() * 19 / 20].map(|nth| times[nth] * 1e3)
}

fn timed(run: impl FnOnce()) -> f64 {
    let start = Instant::now();
    run();
    start.elapsed().as_secs_f64()
}

fn key(nth: usize, kind: u8) -> InputEvent {
    InputEvent {
        kind,
        code: KEYS[nth],
        ..InputEvent::default()
    }
}

/// What to do before a frame: the key goes down before the first, and up before the second.
fn press(nth: usize, frame: u32, push: impl FnOnce(&InputEvent)) {
    match frame {
        0 => push(&key(nth, InputEvent::KEY_DOWN)),
        1 => push(&key(nth, InputEvent::KEY_UP)),
        _ => {}
    }
}

/// The script alone, with nothing drawn: what frames take, and what the dearest spends.
fn undrawn(
    wasm: &[u8],
    starts: u32,
    nth: usize,
    frames: u32,
) -> Result<([f64; 2], u32), ScriptError> {
    let mut bridge = Bridge::load(wasm, WIDTH as f32, HEIGHT as f32)?;
    let mut slowest = 0.0_f64;
    for _ in 0..starts {
        let mut ran = Ok(false);
        slowest = slowest.max(timed(|| ran = bridge.update(DELTA)));
        ran?;
    }
    if starts > 0 && nth == 0 {
        println!("{starts} frames to start, the slowest {:.2}", slowest * 1e3);
    }
    let (mut times, mut most) = (Vec::new(), 0);
    for frame in 0..2 * frames {
        press(nth, frame, |event| bridge.push(event));
        let mut ran = Ok(false);
        let took = timed(|| ran = bridge.update(DELTA));
        ran?;
        if frame >= frames {
            times.push(took);
            most = most.max(bridge.spent());
        }
    }

    Ok((spread(times), most))
}

/// Whole frames, and the pixels of the last.
fn drawn(wasm: &[u8], starts: u32, nth: usize, frames: u32) -> ([f64; 2], Vec<u8>) {
    let mut player = Player::new();
    player
        .set_sw_target(WIDTH, HEIGHT, ColorSpace::ARGB8888)
        .expect("there is a target");
    let _ = player.set_layout(Layout::new(Fit::None, [0.0, 0.0]));
    player
        .load_script_data(wasm, WIDTH as f32, HEIGHT as f32)
        .expect("the demo loads");
    let tick = |player: &mut Player| {
        player.tick(DELTA * 1e3).expect("the demo is drawn");
        assert_eq!(player.script_error(), None);
    };
    for _ in 0..starts {
        tick(&mut player);
    }
    let mut times = Vec::new();
    for frame in 0..2 * frames {
        press(nth, frame, |event| {
            player.script_device_event(event).expect("it is an event");
        });
        let took = timed(|| tick(&mut player));
        if frame >= frames {
            times.push(took);
        }
    }

    (spread(times), bmp(player.pixels()))
}

/// A file of the pixels that anything opens. They are blue first there, as in the target.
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
    let words = head
        .iter()
        .chain(pixels)
        .flat_map(|word| word.to_le_bytes());

    b"BM".iter().copied().chain(words).collect()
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
    if let Some(threads) = number("--threads") {
        set_script_threads(threads);
    }
    let frames = number("--frames").unwrap_or(120);
    let folder = option("--bmp").map(PathBuf::from);

    // ThorVG is initialized while there is one.
    let _player = Player::new();
    println!("milliseconds a frame    undrawn     95%       drawn     95%    millions spent");
    for Demo {
        name,
        starts,
        sizes,
    } in DEMOS
    {
        if !named.is_empty() && !named.iter().any(|named| named == name) {
            continue;
        }
        let wasm = guest::effect(name);
        for (nth, size) in sizes.into_iter().enumerate() {
            let ([alone, alone_95], spent) = match undrawn(&wasm, starts, nth, frames) {
                Ok(took) => took,
                Err(why) => {
                    println!("{name:10}{size:>12}  {why}");
                    continue;
                }
            };
            let ([whole, whole_95], picture) = drawn(&wasm, starts, nth, frames);
            println!(
                "{name:10}{size:>12}{alone:9.2}{alone_95:8.2}{whole:12.2}{whole_95:8.2}{:16.1}",
                f64::from(spent) / 1e6
            );
            if let Some(folder) = &folder {
                let file = folder.join(format!("{name}-{}.bmp", nth + 1));
                std::fs::write(file, picture).expect("the folder is there");
            }
        }
    }
}
