# dotlottie-script

Write scripts for dotLottie in Rust. A script is a small WebAssembly module
kept inside a `.lottie` file. It draws and animates through the runtime's
scene graph: shapes, text, images, the file's own Lottie animations and its
sounds. The same file runs wherever dotLottie does: natively and on mobile in
an interpreter with fixed budgets, on the web in the browser's own engine.

```rust
use dotlottie_script::prelude::*;

struct Pulse {
    dot: Shape,
    time: f32,
}

impl Script for Pulse {
    fn init() -> Self {
        let (width, height) = stage::size();
        let dot = Shape::new()
            .circle(0.0, 0.0, 20.0)
            .fill(Color::hex(0xFF5A28))
            .at(width / 2.0, height / 2.0)
            .add_to(stage::root());
        Self { dot, time: 0.0 }
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        self.dot.opacity(0.6 + 0.4 * (self.time * 4.0).sin());
    }

    fn pointer(&mut self, pointer: Pointer) {
        self.dot.at(pointer.x, pointer.y);
    }
}

script!(Pulse);
```

## Build, pack, run

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown        # → pulse.wasm

# One file with the script and everything it loads by name:
cargo run --manifest-path pack/Cargo.toml -- pulse.wasm -o pulse.lottie --stage 600x600 pop.mp3 Inter-Bold.ttf
# Lottie JSON files join it as animations the script can add by name:
cargo run --manifest-path pack/Cargo.toml -- game.wasm -o game.lottie stage.json tank.json shell.json boom.mp3
# Or add the script to a .lottie that already has animations:
cargo run --manifest-path pack/Cargo.toml -- reel.wasm -o reel.lottie --into emojis.lottie

# Try it:
cargo run --manifest-path ../dotlottie-rs/Cargo.toml --example script -- pulse.lottie
```

The packed script is the one the file opens with: it starts as soon as a
player loads the file, with nothing for the application to call.

A script crate is a `cdylib` that depends on this one. Copy `.cargo/config.toml`
to build with WebAssembly SIMD, and the `[profile.release]` of `Cargo.toml` for
small modules: the examples here are 21 to 90 KB.

## What a script can do

| | |
|-|-|
| `stage` | size, the visible `viewport()` for responsive layout, `hit(x, y)`, `set_transforms` for many nodes at once |
| `Shape` | paths, rectangles, ellipses; fills, gradients, strokes, dashes, trim |
| `Group` | nesting, clips and masks, blend modes, blur, shadow and color effects |
| `Text`, `Image` | fonts and pictures of the file, wrapping, alignment, `bounds()` |
| `Animation` | the file's Lottie animations as nodes: playback, segments and markers, themes, slots |
| `Sound` | sound effects from the file's audio |
| `Script` | `update(dt)`, `pointer`, `key`, `resize`, `message` from the application; `emit` back to it; `animation` when one loops or completes |
| `machine` | set the inputs and fire the events of the state machine running on the same player, and hear its custom events and state changes |
| `Worker` | further instances of the script on other threads, for work too heavy for a frame |

The main animation and the ones a script adds keep the same time. One thing
sets the main one apart: after the last of a counted number of loops it goes
back to its first frame, where an added one rests on its last.

`examples/` has one script per kind of use: procedural art (`garden`),
directing animations (`showreel`), a game (`glowcatch`), an ad that reports
its clicks and fits any canvas (`banner`), a lesson (`wavelab`), a thousand
nodes simulated with SIMD (`swarm`), physics on a worker (`constellation`),
a 2.5D game with sound that fills any canvas (`skimmer`), a shooter that
keeps thousands of bullets in the air and reports its own load (`volley`), a
game made of several hundred instances of the file's animations (`treads`),
car football in an arena drawn in perspective, with bots, a cup and replays
(`kickshift`), and a menu that asks the application to open another file
(`arcade`).
The tests and the script viewer of `dotlottie-rs` build and run them.

## An Android app from one file

`android/` wraps scripted .lottie files in a full-screen app with no code of
its own beyond a canvas, the clock, touches and the Back key. `android/build.sh`
builds the `skimmer`, `volley`, `treads` and `kickshift` examples, packs each into one
.lottie with its sounds and animations, and puts them in `build/arcade.apk`
behind the `arcade` menu. Given .lottie files of your own it wraps those
instead; one alone opens directly. The screen turns to suit each file's stage.

It draws in software, which on the phones tried holds its frame rate better
than OpenGL ES does, except in the very heaviest scenes. These are set with
`adb shell setprop debug.dotlottie.<name> <value>` and read when the app starts:

| | |
|-|-|
| `gl 1` | draw with OpenGL ES |
| `side <pixels>` | the canvas's short side: 720 unless set, stretched over the screen |
| `open <game>` | start in that game |
| `stress <wave>` | sent to the game as `stress:<wave>`; `volley` holds that wave and cannot lose |
| `finish 1` | wait for the GPU each frame, so the logged time includes its work |

Every two seconds it logs, under the tag `dotlottie`, the frame rate, the time
to update and draw, and `Player::script_work()`: how much of its budget the
script's last update used, a number that does not depend on how fast the
machine is.

## Speed

- Built with `+simd128`, plain loops over `f32` slices are vectorized by the
  compiler, and `core::arch::wasm32` is there for the rest. Under the native
  interpreter that is about three times faster than scalar code.
- Every call into the runtime costs about 50 ns natively. For crowds, keep
  `Node`s and `Transform`s in two `Vec`s and send them with `stage::set_transforms`.
- Filling is what a frame costs most. Level and upright edges are much the
  cheapest: rotating a full-canvas scene by a degree can triple the time.
  Hide what has left the canvas, and what is about to pass the camera larger
  than the canvas itself.
- A shape made of thousands of small outlines is drawn in software in strips
  about 64 rows tall, and each strip walks every outline of the shape. Split
  a crowd into one shape per band down the canvas, and add each band's
  outlines from right to left: `volley` draws 1,900 bullets a third faster
  that way.
- A `Worker` shares nothing with the script that started it: jobs and answers
  are bytes (`bytes::of`, `bytes::to`). Natively it is a thread, on the web a
  Web Worker, with no need for cross-origin isolation.

## Limits

Natively a script has a budget of instructions for each call and a memory
cap; one that exceeds them is stopped and the player carries on. Counts of
nodes, path points and the like are capped by the scene. The same holds on
the web: a browser cannot meter instructions, so the runtime rewrites the
script as it loads to count its own, at no cost a frame would show. The two
counts are not the same number but stay within a few percent of each other,
so treat a budget as a guard rail, not as something to run close to.
Loading also draws on the budget, for the work the runtime does that no
instruction shows: an animation by its size (20,000 and 16 a byte, so a 4 KB
one costs what 84,000 instructions do), an image, a sound, a font or a
worker two million each. A call has fifty million, the first one a billion:
make what is large or fixed there. A script
may use the instructions every platform runs: the core set, bulk memory, tail
calls, reference types and SIMD, not relaxed SIMD, threads, exceptions or
garbage collection.

## Other languages

The SDK is a thin layer over a flat interface of numbers and pointers: the
functions of the `dotlottie` import module, listed with their signatures in
`dotlottie-rs/src/script/host.rs`, and the exports `dl_init`, `dl_update`,
`dl_pointer`, `dl_key`, `dl_resize`, `dl_message`, `dl_animation`,
`dl_machine`, `dl_work` and `dl_worker_message`.
Any language that compiles to `wasm32` can use it.
