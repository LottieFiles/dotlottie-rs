# WAMR

The WebAssembly interpreter that runs scripts where the player may not make
code of its own, as on iOS. It is
[WAMR](https://github.com/bytecodealliance/wasm-micro-runtime) 2.4.5, changed:

1. By the patches Rive publishes with
   [rive-runtime](https://github.com/rive-app/rive-runtime/tree/main/scripting/wamr_patches):
   SIMD that is fast, and pairs of instructions run as one.
2. By `dotlottie.patch`: what `src/script/link.rs` writes into every script, the
   counter and the calls, is read as a whole and run as one instruction each. It
   also refuses a stack of more than 4,096 values, which takes long to load.
   And an instance can use the memory of another, for the threads of a script's jobs.

Only the files the player is built from are here. Do not edit them: change
`dotlottie.patch` or the versions in `update.sh`, and run that. `update.sh
--check` tells whether the files are what it makes.

`dotlottie.patch` knows the linker's code by its exact form. When the linker
changes, so does the patch; until it does, scripts run as before but slower, and
the test `the_engine_runs_a_call_as_one` fails. `make test-script` runs it.

It is for 64-bit ARM and x86. Its names are kept out of what the player's shared
library exports, but an app that links the player as a static library cannot have
another WAMR in it.

| Files | License |
| --- | --- |
| WAMR | Apache 2.0 with the LLVM exception: `LICENSE` |
| Rive's changes to it | MIT: `LICENSE.rive` |
| `simde/` | MIT: `LICENSE.simde` |
