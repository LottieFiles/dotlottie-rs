---
default: minor
---

# feat: scripts for dotLottie

A player built with the new `script` feature runs a WebAssembly script that draws with ThorVG, over the animation that plays or by itself: shapes, text, pictures, effects and the animations of its .lottie. `dotlottie-rs/wit/script.wit` is all that a script can call, so it can be written in any language that compiles to WebAssembly. `dotlottie-script/` has a Rust SDK, a C header and examples.

- A .lottie can have scripts, in `w/`, and its manifest says which one starts with it: over an animation, or alone. `set_autoplay_scripts(false)` has a player not start them. This changes `DotLottieManager::active_animation_id`, which is now an `Option`, as a file need not have an animation.
- `load_script` starts one of the file by its id and `load_script_data` one from bytes, with `unload_script`, `is_script_running` and `script_error`, in Rust and on the web. In C they are `dotlottie_load_script`, `dotlottie_load_script_data`, `dotlottie_unload_script`, `dotlottie_is_script_running` and `dotlottie_get_script_error`.
- Pointers, keys, text and scrolling reach a script by `script_input`, or `dotlottie_script_input` in C. `dotlottie-script/web/input.js` hands over what happens on a canvas of a page.
- Scripts can play sounds and music: an MP3 or a WAV of the .lottie, or samples that they make. The player has to be built with the `audio` feature too for them to be heard. On the web they are played by what `set_script_audio` is given.
- Scripts can use SIMD, and can split work over several threads.
- A script that fails or does not return is stopped, and the animation plays on.
- The engine is the browser's on the web, WAMR on iOS, tvOS, watchOS, visionOS and Android, and wasmtime on macOS, Linux and Windows. Android can have wasmtime too, with `--cfg script_wasmtime`. A notarized macOS app needs the `com.apple.security.cs.allow-unsigned-executable-memory` entitlement to run scripts.

The feature is off by default.
