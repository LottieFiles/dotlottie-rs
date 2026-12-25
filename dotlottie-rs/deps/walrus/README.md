# Walrus

An engine for scripts that compiles them as they are loaded, as wasmtime does, and adds a third of
what that adds to the player. It is an **experiment**, to find out whether Android can have it in place of WAMR's
interpreter: [Walrus](https://github.com/Samsung/walrus) of Samsung, with the JIT of
[sljit](https://github.com/zherczeg/sljit).

Its sources are not kept here. `update.sh` gets the commits that it names into `walrus/`, which
git ignores, and `make android-aarch64 ANDROID_SCRIPT_ENGINE=walrus` runs that. With cargo alone:

    dotlottie-rs/deps/walrus/update.sh
    RUSTFLAGS="--cfg script_walrus" cargo build --features script

`make test-script-walrus` runs the tests of scripts on it, on Linux or macOS.

- `dotlottie.h` and `dotlottie.cpp` are what the player calls. `src/script/runtime/walrus.rs` does.
- `dotlottie.patch` changes Walrus:
  1. **An address that is a constant may not wrap.** The JIT took `i32.const -4` with an offset of 8
     to be the address 4, and not one past the end of the memory. So a script could reach what is
     the player's at the bottom of its memory. This is a bug of Walrus's, on every 64-bit machine.
     The interpreter does not have it.
  2. An instance can use the memory of another, for the threads of a script's jobs.
  3. It can be told how much of a thread's stack a script has. What the player does when it is
     called is not counted.
  4. It says whether it compiled a module. If the system gives no memory for code, all functions
     have none, and to call one is a crash. `dotlottie.cpp` has the interpreter run it then.
  5. **A vector outlives a call.** The JIT left a `v128` that is used after a call in one of `v8`
     to `v15`. What is called on arm64 keeps only the lower half of those, so the upper half could
     be another function's: KickSHIFT stopped on its first frame, and Emberline drew other pixels.
     Such a value is in memory now. This is a bug of Walrus's too, on arm64 alone.
- Rust links no `__clear_cache` on Android, which sljit calls once it has written code, so
  `dotlottie.cpp` has one. An app could not load the player without it.

## What it costs

On a phone: "Android" in `benches/script/RESULTS.md`. In short, on a Galaxy S23 calls to the player
take as long as on wasmtime, maths 1.5 times as long, and to load a script a seventh.

An x86-64 server (Xeon, 2.1 GHz), Linux, 2026-12-25, `make bench-script`. Each script draws the
same pixels on it as on wasmtime.

|                                          | WAMR   | Walrus | wasmtime |
| ---------------------------------------- | ------ | ------ | -------- |
| Moving 2,000 nodes                       | 71 µs  | 38 µs  | 41 µs    |
| `set-path` of 2,000                      | 313 µs | 82 µs  | 74 µs    |
| 10,000 particles, scalar                 | 907 µs | 160 µs | 51 µs    |
| 10,000 particles, SIMD                   | 195 µs | 24 µs  | 22 µs    |
| `marbles`, 640 x 360, computing, 1 thread |        | 90 ms  | 54 ms    |
| To load a script of 50 KB                | 5 ms   | 30 ms  | 169 ms   |

All of scripts add 2.1 MB (0.64 MB zipped) to a stripped arm64 library of Linux, built by GCC,
where they add 0.66 MB (0.31 MB) with WAMR.

It is built without its garbage collector, WASI and components. Its memory for code is never
writable while it can be run.

| Files | License |
| --- | --- |
| Walrus | Apache 2.0 |
| its `third_party/wabt` | Apache 2.0 |
| sljit | BSD 2-Clause |
