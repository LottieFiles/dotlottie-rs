# What the player adds to WAMR

[WAMR](https://github.com/bytecodealliance/wasm-micro-runtime) is the WebAssembly interpreter that
runs scripts on iOS and Android. It is in `deps/wamr` as it is published, and `deps/simde` is what
its SIMD is made of. Neither is changed there: `build.rs` applies `dotlottie.patch` to a copy of two
files, the loader and the interpreter.

For scripts:

- What `src/script/link.rs` writes into every script, the calls and the counter if there is a limit,
  is read as a whole and run as one instruction each. `dotlottie_loader.h` reads it, and
  `dotlottie_interp.h` runs it.
- A stack of more than 4,096 values is refused, as it takes long to load.
- An instance can use the memory of another, for the threads of a script's jobs, and tells where its
  globals are: `dotlottie.c`.

For speed, of any code:

- An instruction for vectors is jumped to like any other. `build.rs` gives each `case SIMD_..` a
  label for that. Upstream finds it with a `switch`, and copies each vector by a call. Together
  that was 5 times slower.
- What computes a value writes it straight to the local that a `local.set` or `local.tee` after it
  names. Upstream does it for `local.set` of a number.
- Constant vectors are kept in the frame, as numbers are.

And three mistakes of 2.4.6 with vectors are put right: two of four parts were copied where a branch
takes one along, a local past the first 255 cells was refused, and so was a `select` that names its
type. `src/script/simd_tests.rs` has every instruction and 400 made-up programs come to what they do
on wasmtime.

`dotlottie_loader.h` knows the linker's code by its exact form. When the linker changes, so does
that. Until it does, scripts run as before but slower, and the test `the_engine_runs_a_call_as_one`
fails. `make test-script` runs it.

For another version of WAMR, check out its tag in `deps/wamr`. If the build then says that the patch
does not fit, apply it there with `git apply --reject`, put right what is left, take `git diff` as
the new patch, and undo the change in `deps/wamr`.

It is for 64-bit ARM and x86. Its names are kept out of what the player's shared library exports,
but an app that links the player as a static library cannot have another WAMR in it.
