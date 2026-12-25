//! Builds the scripts in `guest/`, and names their scenes.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const MOVE: f32 = 1.0;
pub const TRANSFORM: f32 = 2.0;
pub const STILL: f32 = 3.0;
pub const CHURN: f32 = 4.0;
pub const MATH: f32 = 5.0;
pub const PATH: f32 = 6.0;
pub const RECT: f32 = 7.0;
pub const IDLE: f32 = 8.0;
pub const ENDLESS: f32 = 9.0;
pub const PARTICLES: f32 = 10.0;
pub const RECURSE: f32 = 11.0;
pub const REFUSED: f32 = 12.0;
pub const HOARD: f32 = 13.0;
pub const GROW: f32 = 14.0;
pub const FLOOD: f32 = 15.0;
pub const WILD: f32 = 16.0;
pub const SCATTERED: f32 = 17.0;
/// `MOVE`, written with the Rust SDK.
pub const SDK: f32 = 80.0;
/// Moves a node to where the last event was.
pub const EVENTS: f32 = 81.0;
pub const EVENT_AT: f32 = 82.0;
pub const VIEWPORT: f32 = 83.0;
/// Moves a node with the pointer, by what the SDK keeps of it.
pub const HELD: f32 = 84.0;
/// Plays a sound that many times.
pub const SOUND_PLAY: f32 = 85.0;
/// Has 32 sounds play, and one after the other get another volume, that many times.
pub const SOUND_VOLUME: f32 = 86.0;
/// The same, and asks how far they are.
pub const SOUND_POSITION: f32 = 87.0;
/// Has that many play on, and does nothing else.
pub const SOUNDING: f32 = 88.0;
/// Reads a number that the app may set, that many times.
pub const INPUT_GET: f32 = 90.0;
/// The same of a list of its own.
pub const INPUT_OWN: f32 = 91.0;
pub const INPUT_SET: f32 = 92.0;
/// Moves a node by each of 200 numbers that the app sets.
pub const DASHBOARD: f32 = 93.0;
/// Draws ten lines through as many points, of lists that the app sets.
pub const CHARTS: f32 = 94.0;
/// The same of lists of its own.
pub const CHARTS_OWN: f32 = 95.0;
/// What has every node do one thing, by its name and its scene. `pick` is asked once
/// for all of them, and from `blur` on the nodes are no shapes.
pub const EACH: [(&str, f32); 61] = [
    ("outline", 18.0),
    ("curve", 19.0),
    ("ellipse", 20.0),
    ("stroke", 21.0),
    ("stroke-style", 22.0),
    ("stroke-first", 23.0),
    ("fill-rule", 24.0),
    ("dash", 25.0),
    ("trim", 26.0),
    ("stops", 27.0),
    ("fill-gradient", 28.0),
    ("stroke-gradient", 29.0),
    ("gradient", 30.0),
    ("gradient-transform", 31.0),
    ("gradient-radial", 32.0),
    ("gradient-conic", 33.0),
    ("rotation", 34.0),
    ("scale", 35.0),
    ("pivot", 36.0),
    ("opacity", 37.0),
    ("visible", 38.0),
    ("blend", 39.0),
    ("bounds", 40.0),
    ("contains", 41.0),
    ("insert-before", 42.0),
    ("clip", 43.0),
    ("mask", 44.0),
    ("duplicate", 45.0),
    ("pick", 46.0),
    ("blur", 48.0),
    ("motion-blur", 49.0),
    ("drop-shadow", 50.0),
    ("effect-fill", 51.0),
    ("tint", 52.0),
    ("tritone", 53.0),
    ("same-effects", 54.0),
    ("set-text", 55.0),
    ("font-size", 56.0),
    ("text-fill", 57.0),
    ("text-gradient", 58.0),
    ("text-outline", 59.0),
    ("italic", 60.0),
    ("spacing", 61.0),
    ("align", 62.0),
    ("box", 63.0),
    ("line-count", 64.0),
    ("measure", 65.0),
    ("picture-load", 66.0),
    ("pixels", 67.0),
    ("picture-size", 68.0),
    ("natural-size", 69.0),
    ("filter", 70.0),
    ("animation-load", 71.0),
    ("play-pause", 72.0),
    ("frame", 73.0),
    ("set-frame", 74.0),
    ("speed", 75.0),
    ("looping", 76.0),
    ("segment", 77.0),
    ("is-complete", 78.0),
    ("playing", 79.0),
];

/// All of those in turn.
pub const EVERY: f32 = 47.0;

/// Of what `PARTICLES` with 200 of them asks in 30 frames of 0.016 seconds.
pub const PARTICLES_HASH: u32 = 1_837_230_663;
/// The same of `EVERY`.
pub const EVERY_HASH: u32 = 1_301_709_513;

/// The script, once it is sure that Walrus compiles it. Where it gets no memory for code it
/// interprets one without a word, and what is measured would not be what it is there for.
fn compiled(wasm: Vec<u8>) -> Vec<u8> {
    #[cfg(script_walrus)]
    {
        let _engine = dotlottie_rs::Player::new();
        assert_eq!(dotlottie_rs::script_bench::is_compiled(&wasm), Ok(true));
    }

    wasm
}

/// The guest, with or without SIMD. Where there is no cargo, as on a phone, it is
/// taken from the folder `SCRIPT_GUESTS` names, as `simd.wasm` or `scalar.wasm`.
pub fn build(has_simd: bool) -> Vec<u8> {
    let name = if has_simd { "simd" } else { "scalar" };
    if let Some(folder) = std::env::var_os("SCRIPT_GUESTS") {
        let guest = std::fs::read(PathBuf::from(folder).join(name).with_extension("wasm"));
        return compiled(guest.expect("the guest is in SCRIPT_GUESTS"));
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let status = Command::new("cargo")
        .args(["build", "--release", "--target", "wasm32-unknown-unknown"])
        .arg("--manifest-path")
        .arg(root.join("benches/script/guest/Cargo.toml"))
        .arg("--target-dir")
        .arg(&target)
        .env(
            "RUSTFLAGS",
            if has_simd {
                "-Ctarget-feature=+simd128"
            } else {
                ""
            },
        )
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the guest builds");

    let guest = std::fs::read(target.join("wasm32-unknown-unknown/release/script_guest.wasm"));

    compiled(guest.expect("the guest is where it was built"))
}

/// An effect of the Rust SDK, by the name of its example. On a phone they are where the
/// guests are.
pub fn effect(name: &str) -> Vec<u8> {
    if let Some(folder) = std::env::var_os("SCRIPT_GUESTS") {
        let effect = std::fs::read(PathBuf::from(folder).join(name).with_extension("wasm"));
        return compiled(effect.expect("the effect is in SCRIPT_GUESTS"));
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("effects");
    let status = Command::new("cargo")
        .args(["build", "--release", "--target", "wasm32-unknown-unknown"])
        .args(["--example", name, "--manifest-path"])
        .arg(root.join("../dotlottie-script/rust/Cargo.toml"))
        .arg("--target-dir")
        .arg(&target)
        .env("RUSTFLAGS", "-Ctarget-feature=+simd128")
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the effect builds");

    let built = target.join("wasm32-unknown-unknown/release/examples");
    let effect = std::fs::read(built.join(name).with_extension("wasm"));

    compiled(effect.expect("the effect is where it was built"))
}
