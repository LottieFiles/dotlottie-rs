---
default: minor
---

# feat: scripts for dotLottie

A player built with the new `script` feature runs a WebAssembly script that draws with ThorVG, over the animation that plays or by itself: shapes, text, pictures, effects and the animations of its .lottie. `dotlottie-rs/wit/script.wit` is all that a script can call, so it can be written in any language that compiles to WebAssembly. `dotlottie-script/` has an example, in Rust.

- A .lottie can have scripts, in `w/`, and its manifest says which one starts with it: over an animation, or alone. `set_autoplay_scripts(false)` has a player not start them. This changes `DotLottieManager::active_animation_id`, which is now an `Option`, as a file need not have an animation.
- `load_script` starts one of the file by its id and `load_script_data` one from bytes, with `unload_script`, `is_script_running` and `script_error`, in Rust and on the web. In C they are `dotlottie_load_script`, `dotlottie_load_script_data`, `dotlottie_unload_script`, `dotlottie_is_script_running` and `dotlottie_get_script_error`.
- A script can have inputs: numbers, booleans, colors, choices, texts, lists of numbers and triggers. The manifest lists them (`ManifestScript::inputs`), so that a UI can be built around them, and both the app and the script read and set them. In Rust that is `set_script_input`, `script_input` and `poll_script_input`, in C `dotlottie_set_script_input`, `dotlottie_get_script_input` and `dotlottie_poll_script_input`, and on the web `set_script_number` and one for each other kind, `script_input` and `poll_script_input`. What is set before a script starts is there from its start on, such as a saved game.
- Pointers, keys, text and scrolling reach a script by `script_device_event`, or `dotlottie_script_device_event` in C.
- Scripts can fill the slots of an animation that they show (colors, texts, images, numbers and points), each node for itself, and find its markers by name.
- Scripts can log, and the app reads that line by line with `poll_script_log` (`dotlottie_poll_script_log` in C). They can ask for the date and the time, and for a number to start their random numbers with, which `set_script_seed` (`dotlottie_set_script_seed`) makes the same each time.
- Scripts can play sounds and music: an MP3 or a WAV of the .lottie, or samples that they make. The player has to be built with the `audio` feature too for them to be heard. On the web they are played by what `set_script_audio` is given.
- Scripts can have the GPU draw, by shaders in WGSL and meshes in 3D, which a picture node shows. A shader is a file in the `x/` of the .lottie. This takes a player that is built with wgpu, and scripts find no shader in all others.
- Scripts can use SIMD. They can split the work of a frame over several threads, as jobs, and have workers do what takes longer than a frame. All scripts of an app share the threads. `set_script_threads`, or `dotlottie_set_script_threads` in C, says how many there may be.
- On the web, jobs run on several threads where the page is cross-origin isolated, and workers on any page. `set_script_threads_url` loads the threads from an address of the app's, for a page whose Content-Security-Policy has no `blob:` for workers.
- A script that fails or does not return is stopped, and the animation plays on.
- The engine is the browser's on the web, WAMR on iOS, tvOS, watchOS, visionOS and Android, and wasmtime on macOS, Linux and Windows. A notarized macOS app needs the `com.apple.security.cs.allow-unsigned-executable-memory` entitlement to run scripts.

The feature is off by default.
