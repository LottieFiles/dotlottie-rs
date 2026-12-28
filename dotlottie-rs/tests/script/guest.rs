use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const MOVE: f32 = 1.0;
pub const STILL: f32 = 2.0;
pub const IDLE: f32 = 3.0;
pub const ENDLESS: f32 = 4.0;
pub const PARTICLES: f32 = 5.0;
pub const RECURSE: f32 = 6.0;
pub const REFUSED: f32 = 7.0;
pub const HOARD: f32 = 8.0;
pub const FLOOD: f32 = 9.0;
pub const WILD: f32 = 10.0;

pub fn build(has_simd: bool) -> Vec<u8> {
    let name = if has_simd { "simd" } else { "scalar" };
    if let Some(folder) = std::env::var_os("SCRIPT_GUESTS") {
        let guest = std::fs::read(PathBuf::from(folder).join(name).with_extension("wasm"));
        return guest.expect("the guest is in SCRIPT_GUESTS");
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let flags = if has_simd {
        "-Ctarget-feature=+simd128"
    } else {
        ""
    };
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/script-guest")
        .join(name);
    let status = Command::new("cargo")
        .args(["build", "--release", "--lib"])
        .args(["--target", "wasm32-unknown-unknown"])
        .arg("--manifest-path")
        .arg(root.join("tests/script/guest/Cargo.toml"))
        .arg("--target-dir")
        .arg(&target)
        .env("RUSTFLAGS", flags)
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the guest builds");
    let guest = std::fs::read(target.join("wasm32-unknown-unknown/release/script_guest.wasm"));

    guest.expect("the guest is where it was built")
}
