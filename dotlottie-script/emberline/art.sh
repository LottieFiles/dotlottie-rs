#!/bin/sh
# Makes all that is in lottie/ anew: every picture is ray traced and every sound computed.
# It takes some minutes on every core, and needs `cwebp` and `lame`.
#   ./art.sh                  all of it
#   ./art.sh house-loft sky   these pictures only
# RAYS=8 SCALE=0.6 make a rough one, to look at while something is changed.
set -e
here=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
cargo build --release --manifest-path "$here/bake/Cargo.toml"
bake=$CARGO_TARGET_DIR/release/emberline-bake
out=$CARGO_TARGET_DIR/art
mkdir -p "$out" "$here/lottie/i" "$here/lottie/u"
hour="sky row-far row-middle row-near house-loft house-brick house-terrace house-tower house-works
prop-cooler prop-chimney prop-skylight prop-pipe prop-hut prop-tank prop-mast prop-beacon
crate-0 crate-1 crate-2 front-bush"
all=$hour
for name in $hour; do all="$all night-$name dawn-$name"; done
for name in ${*:-$all}; do
    case $name in
        *sky) rays=1 scale=1.0 ;;
        *row-*) rays=96 scale=1.0 ;;
        *prop-*) rays=110 scale=1.1 ;;
        *) rays=72 scale=1.2 ;;
    esac
    "$bake" picture "$name" "$out/$name.png" "${RAYS:-$rays}" "${SCALE:-$scale}"
    cwebp -quiet -q 86 -alpha_q 90 -m 5 "$out/$name.png" -o "$here/lottie/i/$name.webp"
done
if [ $# -eq 0 ]; then
    "$bake" sounds "$here/lottie/u"
    lame --quiet -b 112 "$here/lottie/u/music.wav" "$here/lottie/u/music.mp3"
    rm "$here/lottie/u/music.wav"
fi
