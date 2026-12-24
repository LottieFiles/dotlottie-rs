#!/bin/sh
# Builds the game and packs it as release/emberline.lottie. `./build.sh quick` is there sooner.
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
profile=${1:-release}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
# What panics say has the paths of the source in it. The game is given away, so not with the names of
# the folders that are here.
RUSTFLAGS="-Ctarget-feature=+simd128 --remap-path-prefix=$HOME=home" cargo build --profile "$profile" --target wasm32-unknown-unknown --manifest-path "$here/game/Cargo.toml"
pack=$CARGO_TARGET_DIR/pack
rm -rf "$pack"
cp -R "$here/lottie" "$pack"
mkdir "$pack/w"
cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/$profile/emberline.wasm" "$pack/w/game.wasm"
mkdir -p "$root/release"
rm -f "$root/release/emberline.lottie"
cd "$pack" && zip -q -9 -X -D -r "$root/release/emberline.lottie" .
ls -l "$root/release/emberline.lottie"
