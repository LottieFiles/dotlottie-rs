#!/bin/sh
# Builds the arcade: each game as one scripted .lottie, and an APK around them.
#
#   ./build.sh                     # build/arcade.apk with this repository's games
#   ./build.sh one.lottie [more]   # the APK around other scripted .lottie files
#
# The games are left in build/games, to open in any other player.
#
# Needs the Android SDK and NDK, python3, and
# `rustup target add wasm32-unknown-unknown aarch64-linux-android`.
set -e
cd "$(dirname "$0")"
TARGET=${CARGO_TARGET_DIR:-$PWD/build/target}
export CARGO_TARGET_DIR=$TARGET
rm -rf build/games build/apk && mkdir -p build/games build/apk/lib/arm64-v8a

pack() {
    script=$1 && out=$2 && shift 2
    (cd ../pack && cargo run --quiet --release -- \
        "$TARGET/wasm32-unknown-unknown/release/examples/$script.wasm" -o "$out" "$@")
}

if [ $# -gt 0 ]; then
    cp "$@" build/games/
else
    mkdir -p build/sounds
    python3 sounds.py build/sounds > /dev/null
    mkdir -p build/kickshift
    python3 ../examples/kickshift/sounds.py build/kickshift
    (cd .. && cargo build --release --target wasm32-unknown-unknown \
        --example skimmer --example treads --example volley --example kickshift)
    pack skimmer "$PWD/build/games/skimmer.lottie" --stage 720x1280 "$PWD"/build/sounds/*.wav
    pack volley "$PWD/build/games/volley.lottie" --stage 720x1280 \
        "$PWD"/build/sounds/crash.wav "$PWD"/build/sounds/light.wav \
        "$PWD"/build/sounds/close.wav "$PWD"/build/sounds/start.wav "$PWD"/build/sounds/over.wav
    pack treads "$PWD/build/games/treads.lottie" \
        "$PWD"/../examples/treads/art/*.json "$PWD"/../examples/treads/sounds/*.mp3
    pack kickshift "$PWD/build/games/kickshift.lottie" --stage 1280x720 \
        "$PWD"/../examples/kickshift/art/*.json "$PWD"/build/kickshift/*.wav
fi
(cd .. && cargo build --release --target wasm32-unknown-unknown --example arcade)
pack arcade "$PWD/build/menu.lottie" --stage 720x1280

SDK=${ANDROID_HOME:-$HOME/Library/Android/sdk}
NDK=${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort | tail -1)}
TOOLS=$(ls -d "$SDK"/build-tools/* | sort | tail -1)
PLATFORM=$(ls -d "$SDK"/platforms/android-* | sort | tail -1)
TC=$NDK/toolchains/llvm/prebuilt/$(ls "$NDK/toolchains/llvm/prebuilt" | head -1)
CLANG=$TC/bin/aarch64-linux-android26-clang

ANDROID_NDK_HOME=$NDK CC=$CLANG CXX=$CLANG++ CLANG_PATH=$CLANG \
    AR=$TC/bin/llvm-ar RANLIB=$TC/bin/llvm-ranlib \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$CLANG \
    BINDGEN_EXTRA_CLANG_ARGS="-isysroot $TC/sysroot" \
    cargo build --release --target aarch64-linux-android

mkdir -p build/apk/assets/games
cp "$TARGET/aarch64-linux-android/release/libplayer.so" build/apk/lib/arm64-v8a/
"$TC/bin/llvm-strip" -o build/apk/lib/arm64-v8a/libc++_shared.so \
    "$TC/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"
cp build/games/*.lottie build/apk/assets/games/
cp build/menu.lottie build/apk/assets/
"$TOOLS/aapt2" compile --dir res -o build/res.zip
"$TOOLS/aapt2" link -o build/unaligned.apk --manifest AndroidManifest.xml \
    -I "$PLATFORM/android.jar" -A build/apk/assets build/res.zip
(cd build/apk && zip -q -r ../unaligned.apk lib)
"$TOOLS/zipalign" -f -p 4 build/unaligned.apk build/aligned.apk
"$TOOLS/apksigner" sign --ks "${KEYSTORE:-$HOME/.android/debug.keystore}" \
    --ks-pass "pass:${KEYSTORE_PASS:-android}" --out build/arcade.apk build/aligned.apk
rm -rf build/unaligned.apk build/aligned.apk build/res.zip build/arcade.apk.idsig build/apk
ls -l build/games/*.lottie build/arcade.apk
