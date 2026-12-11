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
# Or add the script to a .lottie that already has animations:
cargo run --manifest-path pack/Cargo.toml -- reel.wasm -o reel.lottie --into emojis.lottie

# Try it:
cargo run --manifest-path ../dotlottie-rs/Cargo.toml --example script -- pulse.lottie
```

A script crate is a `cdylib` that depends on this one. Copy `.cargo/config.toml`
to build with WebAssembly SIMD, and the `[profile.release]` of `Cargo.toml` for
small modules: the examples here are 21 to 56 KB.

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
nodes simulated with SIMD (`swarm`) and physics on a worker (`constellation`).
The tests and the script viewer of `dotlottie-rs` build and run them.

## Speed

- Built with `+simd128`, plain loops over `f32` slices are vectorized by the
  compiler, and `core::arch::wasm32` is there for the rest. Under the native
  interpreter that is about three times faster than scalar code.
- Every call into the runtime costs about 50 ns natively. For crowds, keep
  `Node`s and `Transform`s in two `Vec`s and send them with `stage::set_transforms`.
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
so treat a budget as a guard rail, not as something to run close to. A script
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
