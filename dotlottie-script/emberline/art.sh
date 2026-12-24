#!/bin/sh
# Makes what is in lottie/i anew: the pictures that the first level begins with, rough, as the game
# makes its own only once it runs. `FILES` in game/src/studio.rs has the same names. Needs `cwebp`.
set -e
here=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
cargo build --release --manifest-path "$here/bake/Cargo.toml"
out=$CARGO_TARGET_DIR/art
mkdir -p "$out" "$here/lottie/i"
# They are seen for some seconds, and take a seventh part of the file as they are.
for one in sky:60 row-far:50 row-middle:50 row-near:45 house-terrace:45; do
    name=${one%:*}
    "$CARGO_TARGET_DIR/release/emberline-bake" rough "$name" "$out/$name.png"
    cwebp -quiet -q "${one#*:}" -alpha_q 60 -m 6 "$out/$name.png" -o "$here/lottie/i/$name.webp"
done
