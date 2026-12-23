---
default: minor
---

# feat: scripts for dotLottie

A player built with the new `script` feature runs a WebAssembly script that draws with ThorVG, over the animation that plays or by itself: shapes, text, pictures, effects and the animations of its .lottie. `dotlottie-rs/wit/script.wit` is all that a script can call, so it can be written in any language that compiles to WebAssembly. `dotlottie-script/` has a Rust SDK, a C header and examples.

- `load_script`, `unload_script` and `script_error` in Rust and on the web, and `dotlottie_load_script`, `dotlottie_unload_script` and `dotlottie_get_script_error` in C.
- Pointers, keys, text and scrolling reach a script by `script_input`, or `dotlottie_script_input` in C. `dotlottie-script/web/input.js` hands over what happens on a canvas of a page.
- Scripts can use SIMD, and can split work over several threads.
- A script that fails or does not return is stopped, and the animation plays on.
- The engine is the browser's on the web, JavaScriptCore on macOS, WAMR on iOS, tvOS, watchOS, visionOS and Android, and wasmtime on Linux and Windows. Android and macOS builds can choose another with `--cfg script_wasmtime` or `--cfg script_wamr`.

The feature is off by default.
