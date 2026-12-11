#!/bin/sh
# Builds the example scripts and copies them to dotlottie-rs/assets/scripts.
set -eu
cd "$(dirname "$0")"
target_dir="${CARGO_TARGET_DIR:-target}"
cargo build --release --target wasm32-unknown-unknown --examples
out=../dotlottie-rs/assets/scripts
mkdir -p "$out"
for example in examples/*.rs; do
    name="$(basename "$example" .rs)"
    cp "$target_dir/wasm32-unknown-unknown/release/examples/$name.wasm" "$out/$name.wasm"
done
ls -l "$out"/*.wasm
