# Scripts for dotLottie

A script is a WebAssembly module that draws: shapes, text, pictures and the animations of
its `.lottie`, over the animation that plays or by itself. The same file runs on every
platform. It has no access to anything else.

[`script.wit`](../dotlottie-rs/wit/script.wit) is all that a script can call, and says
what each function does. Anything that compiles to WebAssembly can call it. What is here
makes that easier:

| Folder  | For        | Examples                                                       |
| ------- | ---------- | -------------------------------------------------------------- |
| `rust/` | Rust       | [`fire`](rust/examples/fire.rs), [`explosion`](rust/examples/explosion.rs), [`light`](rust/examples/light.rs), [`lava`](rust/examples/lava.rs) |
| `c/`    | C and C++  | [`snow`](c/examples/snow.c)                                    |

`make script-examples` at the root of the repository compiles all of them into
`release/script-examples`.

## In Rust

```rust
use dotlottie_script::*;

struct Badge {
    star: Shape,
}

impl Script for Badge {
    // Once: compose what is there from the start.
    fn init(stage: Size) -> Self {
        let star = Shape::new();
        star.star(5, 80.0, 40.0).fill(0xFFC828FF);
        star.set_position(stage.width / 2.0, stage.height / 2.0);
        root().add(&star);
        Badge { star }
    }

    // Each frame: change what is to change.
    fn update(&mut self, delta: f32) {
        self.star.rotate_by(delta);
    }
}

export!(Badge);
```

With `crate-type = ["cdylib"]` in its `Cargo.toml`:

    RUSTFLAGS="-Ctarget-feature=+simd128" cargo build --release --target wasm32-unknown-unknown

### Work on every core

```rust
parallel(&mut self.dots, |nth, dot| dot.step(nth, delta));
```

does the closure with every item, on all the cores the player may use, and goes on once all
are done. The closure reads what it likes and writes its own item. It may not allocate, nor
call the player: gather what the items came to, and draw it after. [`lava`](rust/examples/lava.rs)
does so with the rows of a picture. Each thread needs a stack of its own, so such a script
is linked with one flag more:

    RUSTFLAGS="-Ctarget-feature=+simd128 -Clink-arg=--export=__stack_pointer" cargo build …

The closure has 64 KiB of stack, whatever the script has: on a thread of its own, a local
array larger than that writes over other memory, and nothing says so. Keep large buffers in
the script and not on the stack. Within that the result is the same on any number of cores,
one included, which is what there is on macOS and on a web page that is not cross-origin
isolated.

## In C

`c/dotlottie_script.h` is all there is to include. No library is needed, nor any of C's.

    clang --target=wasm32 -O3 -msimd128 -mbulk-memory -nostdlib -Wl,--no-entry -o snow.wasm snow.c

With jobs (`DL_JOB` and `dl_jobs_run`), add `-Wl,--export=__stack_pointer`.

The clang that comes with Xcode makes no WebAssembly. That of Homebrew's `llvm` does.

## In an app

| Rust                                  | C                                                    | Web                                    |
| ------------------------------------- | ---------------------------------------------------- | -------------------------------------- |
| `player.load_script(&wasm, 800.0, 600.0)` | `dotlottie_load_script(player, wasm, size, 800, 600)` | `player.load_script(wasm, 800, 600)` |
| `player.unload_script()`              | `dotlottie_unload_script(player)`                    | `player.unload_script()`               |
| `player.script_error()`               | `dotlottie_get_script_error(player, …)`              | `player.script_error()`                |

The two numbers are the stage: what the script is told it has, and is fitted to the canvas
as an animation of that size would be. The player has to be built with the feature
`script`. A script that fails or does not return is stopped, and the animation plays on.

## To have it fast

- Setting something is written down in the script's own memory, and costs some
  nanoseconds. Asking (`bounds`, `contains`, `pick`, `measure`, `frame`) has the player do
  all that was written down first, and answer: about a tenth of a microsecond natively,
  and one on the web. `measure` and `line-count` lay the text out, which takes three more.
- Make nodes in `init` and hide those that are not needed, rather than make and drop them
  each frame.
- Work of a quarter of a millisecond or more is faster on every core (`parallel`;
  `dl_jobs_run` in C). Less than that may not be: the threads have to wake up first.
- Give a long path at once (`set-path`; `Path` in Rust), not line by line.
- Compile with SIMD. A player whose engine has none says so (`SimdUnsupported`), and can
  then be given a build without.
- Drawing takes most of a frame. Blurs and masks of large groups take the most of that.
