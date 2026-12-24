#!/bin/sh
# Builds the game and packs it as release/emberline.lottie. `./build.sh quick` is there sooner, and
# larger. Needs `wasm-opt`, of binaryen.
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
profile=${1:-release}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
cargo build --release --manifest-path "$here/bake/Cargo.toml"
# What panics say has the paths of the source in it. The game is given away, so not with the names of
# the folders that are here.
RUSTFLAGS="-Ctarget-feature=+simd128 --remap-path-prefix=$HOME=home" cargo build --profile "$profile" --target wasm32-unknown-unknown --manifest-path "$here/game/Cargo.toml"
pack=$CARGO_TARGET_DIR/pack
rm -rf "$pack"
cp -R "$here/lottie" "$pack"
mkdir "$pack/w"
wasm-opt -O3 --all-features --strip-debug --strip-producers --strip-target-features "$CARGO_TARGET_DIR/wasm32-unknown-unknown/$profile/emberline.wasm" -o "$pack/w/game.wasm"
mkdir -p "$root/release"
out=$root/release/emberline.lottie
"$CARGO_TARGET_DIR/release/emberline-bake" pack "$pack" "$out"
# It is to stay below half a megabyte.
[ "$profile" != release ] || [ "$(wc -c < "$out")" -lt 500000 ] || { echo "that is too large" >&2; exit 1; }
